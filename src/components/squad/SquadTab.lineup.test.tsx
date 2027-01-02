import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { i18nReady } from "../../i18n";
import type { GameStateData, PlayerData, TeamData } from "../../store/gameStore";
import { createPlayer, createSeasonContext, defaultTeamTraining } from "../../test-utils/factories";
import { resetTacticsLineupCache } from "../../hooks/useTacticsLineupProjection";
import SquadTab from "./SquadTab";

/**
 * The Squad tab reads the club's slots from the backend's lineup, a moved slot as moved. A lineup
 * change works out from those slots, so it waits for the lineup to answer. Its own file, so that
 * `SquadTab.test.tsx`, which is already over the size ceiling, does not grow.
 */

// The backend's answers, stood in for by the shared canned hooks, as in SquadTab.test.tsx.
const familiarityPlayers = vi.hoisted(() => new Map<string, unknown>());

beforeAll(async () => {
  await i18nReady;
});

vi.mock("../../hooks/useMoraleBands", () => ({
  useMoraleBands: () => ({ 80: { label_key: "tactics.moraleLevels.okay", tone: "fair" } }),
}));

vi.mock("../../hooks/useFamiliarity", async () => {
  const { cannedFamiliarityModule } = await import("../../test-utils/familiarity");
  return cannedFamiliarityModule(
    (playerId) => familiarityPlayers.get(playerId) as PlayerData | undefined,
    () => true,
  );
});

vi.mock("../../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../../test-utils/positionTable");
  return cannedPositionsModule();
});

vi.mock("../../hooks/useContractWarningStages", () => ({
  useContractRiskLevels: () => () => "stable",
}));

vi.mock("../../hooks/useRatingTiers", async () => {
  const { cannedRatingTiersModule } = await import("../../test-utils/ratingTiers");
  return cannedRatingTiersModule();
});

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, fallback?: string | Record<string, unknown>) =>
      typeof fallback === "string" ? fallback : key,
    i18n: { language: "en" },
  }),
  initReactI18next: { type: "3rdParty", init: () => {} },
}));

const NATURALS = [
  ["gk1", "Goalkeeper"],
  ["d1", "LeftBack"],
  ["d2", "CenterBack"],
  ["d3", "CenterBack"],
  ["d4", "RightBack"],
  ["m1", "LeftMidfielder"],
  ["m2", "CentralMidfielder"],
  ["m3", "CentralMidfielder"],
  ["m4", "RightMidfielder"],
  ["f1", "Striker"],
  ["f2", "Striker"],
] as const;

const makePlayer = (id: string, position: string, overrides: Partial<PlayerData> = {}) => {
  const player = createPlayer({
    id,
    match_name: id.toUpperCase(),
    full_name: `Player ${id}`,
    date_of_birth: "1998-01-01",
    position,
    natural_position: position,
    condition: 100,
    morale: 80,
    team_id: "team1",
    match_day_eligible: true,
    ...overrides,
  });
  familiarityPlayers.set(player.id, player);
  return player;
};

/** A 4-4-2 of naturals saved in slot order, a natural defensive midfielder on the bench, and slot 8
 *  (right midfield) moved to defensive midfield by the manager. */
const makeGameState = (): GameStateData => {
  const team = {
    id: "team1",
    name: "Test FC",
    short_name: "TFC",
    country: "England",
    city: "Test City",
    stadium_name: "Test Ground",
    stadium_capacity: 20000,
    finance: 1000000,
    manager_id: "mgr1",
    reputation: 50,
    wage_budget: 100000,
    transfer_budget: 500000,
    season_income: 0,
    season_expenses: 0,
    formation: "4-4-2",
    play_style: "Balanced",
    ...defaultTeamTraining,
    founded_year: 1900,
    colors: { primary: "#00ff00", secondary: "#ffffff" },
    starting_xi_ids: NATURALS.map(([id]) => id),
    slot_positions: NATURALS.map(([, position], slot) =>
      slot === 8 ? "DefensiveMidfielder" : position,
    ),
    form: [],
    history: [],
  } as unknown as TeamData;
  return {
    season_context: createSeasonContext(),
    clock: { current_date: "2026-08-01", start_date: "2026-08-01" },
    manager: {
      display_name: "Test Manager",
      id: "mgr1",
      first_name: "Test",
      last_name: "Manager",
      date_of_birth: "1980-01-01",
      nationality: "GB",
      reputation: 50,
      satisfaction: 50,
      fan_approval: 50,
      team_id: "team1",
      career_stats: {
        matches_managed: 0,
        wins: 0,
        draws: 0,
        losses: 0,
        trophies: 0,
        best_finish: null,
      },
      career_history: [],
    },
    teams: [team],
    players: [
      ...NATURALS.map(([id, position]) => makePlayer(id, position)),
      makePlayer("dm", "DefensiveMidfielder", { match_name: "Bench DM" }),
    ],
    staff: [],
    messages: [],
    news: [],
    league: null,
    scouting_assignments: [],
    board_objectives: [],
  };
};

describe("SquadTab lineup changes and the club's slots", () => {
  const mockedInvoke = vi.mocked(invoke);

  beforeEach(() => {
    mockedInvoke.mockReset();
    // The lineup is cached per revision across renders: a test must not read an earlier test's answer.
    resetTacticsLineupCache();
  });

  /** Given the server grades 80 as Okay, when Squad opens, then it names the grade on the roster. */
  it("presents morale from the supplied table", async () => {
    const state = makeGameState();
    mockedInvoke.mockImplementation(async (command: string) =>
      command === "get_squad" ? state.players : undefined,
    );
    render(
      <SquadTab
        gameState={state}
        managerId="mgr1"
        onSelectPlayer={vi.fn()}
        onGameUpdate={vi.fn()}
      />,
    );
    expect((await screen.findAllByTitle(/80 · Okay/))[0]).toHaveClass("text-tone-fair");
  });

  /**
   * Given a bench defensive midfielder, slot 8 moved to defensive midfield, the squad answered and
   *       the backend's lineup still pending
   * When "Make starter" is chosen on his row, and then the lineup answers
   * Then it is disabled and saves nothing while the lineup is pending (the formation's own
   *      positions would send him to an unmoved slot), and once it has answered he is saved into
   *      the moved slot.
   */
  it("saves a promote into the moved slot only once the backend's lineup has answered", async () => {
    const state = makeGameState();
    let answerLineup: (lineup: unknown) => void = () => {};
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_squad") return state.players;
      if (command === "get_tactics_lineup") {
        return new Promise((resolve) => (answerLineup = resolve));
      }
      if (command === "set_starting_xi") return state;
      return undefined;
    });
    render(
      <SquadTab
        gameState={state}
        managerId="mgr1"
        onSelectPlayer={vi.fn()}
        onGameUpdate={vi.fn()}
      />,
    );
    await act(async () => {}); // the squad has answered for this revision

    const benchRow = screen.getByText("Bench DM").closest("tr") as HTMLTableRowElement;
    fireEvent.contextMenu(benchRow);
    const makeStarter = screen.getByRole("menuitem", { name: "squad.makeStarter" });
    expect(makeStarter).toBeDisabled();
    fireEvent.click(makeStarter);
    await act(async () => {});
    expect(mockedInvoke).not.toHaveBeenCalledWith("set_starting_xi", expect.anything());

    await act(async () =>
      answerLineup({
        formation: "4-4-2",
        eleven: NATURALS.map(([id, position], slot) => ({
          position: slot === 8 ? "DefensiveMidfielder" : position,
          player_id: id,
          role: "Standard",
          familiarity: "natural",
          can_become: [position],
        })),
        slot_positions: NATURALS.map(([, position], slot) =>
          slot === 8 ? "DefensiveMidfielder" : position,
        ),
        substitutes: ["dm"],
        reserves: [],
      }),
    );
    fireEvent.contextMenu(screen.getByText("Bench DM").closest("tr") as HTMLTableRowElement);
    const enabled = screen.getByRole("menuitem", { name: "squad.makeStarter" });
    expect(enabled).toBeEnabled();
    fireEvent.click(enabled);

    await waitFor(() => {
      const saved = mockedInvoke.mock.calls.find(([command]) => command === "set_starting_xi");
      if (!saved) throw new Error("the lineup was not saved");
      expect((saved[1] as { playerIds: string[] }).playerIds[8]).toBe("dm");
    });
  });

  /**
   * Given a starter and a player on the bench, the squad and the backend's lineup answered
   * When "Send to bench" is chosen on the starter's row, and the backend first refuses, then saves
   * Then the backend is asked to bench him and picks who comes in (the screen sends no eleven); the
   *      refusal is shown, and the saved game is handed on.
   */
  it("leaves who comes in for a benched starter to the backend", async () => {
    const state = makeGameState();
    const saved = { ...state };
    const onGameUpdate = vi.fn();
    const answers = [() => Promise.reject("be.error.nobodyToComeIn"), () => Promise.resolve(saved)];
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_squad") return state.players;
      if (command === "get_tactics_lineup") {
        return {
          formation: "4-4-2",
          eleven: NATURALS.map(([id, position]) => ({
            position,
            player_id: id,
            role: "Standard",
            familiarity: "natural",
            can_become: [position],
          })),
          slot_positions: NATURALS.map(([, position]) => position),
          substitutes: ["dm"],
          reserves: [],
        };
      }
      if (command === "bench_starter") return answers.shift()?.();
      return undefined;
    });
    render(
      <SquadTab
        gameState={state}
        managerId="mgr1"
        onSelectPlayer={vi.fn()}
        onGameUpdate={onGameUpdate}
      />,
    );
    await act(async () => {}); // the squad and the lineup have answered for this revision
    const sendToBench = async () => {
      const row = screen.getByText("GK1").closest("tr") as HTMLTableRowElement;
      fireEvent.contextMenu(row);
      await act(async () => {
        fireEvent.click(screen.getByRole("menuitem", { name: "squad.sendToBench" }));
      });
    };

    await sendToBench();
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Nobody who may play today is left to take this player's place.",
    );
    expect(onGameUpdate).not.toHaveBeenCalled();

    await sendToBench();
    expect(onGameUpdate).toHaveBeenCalledWith(saved);
    const writes = mockedInvoke.mock.calls.filter(([command]) =>
      ["bench_starter", "set_starting_xi"].includes(command),
    );
    const benched = ["bench_starter", { careerToken: 0, playerId: "gk1" }];
    expect(writes).toEqual([benched, benched]);
  });

  /**
   * Given a saved eleven of naturals, a bench defensive midfielder, and a backend lineup that has
   *       answered with him in the last slot in place of the saved second striker
   * When the squad is read through the "Starting XI" filter
   * Then the defensive midfielder is a starter and the striker is not: who starts is the backend's
   *      eleven, not the saved one.
   */
  it("draws the backend's eleven when its answer replaces a saved starter", async () => {
    const state = makeGameState();
    const eleven = NATURALS.map(([id, position]) => ({
      position,
      player_id: id === "f2" ? "dm" : id,
      role: "Standard",
      familiarity: "natural",
      can_become: [position],
    }));
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_squad") return state.players;
      if (command === "get_tactics_lineup") {
        return {
          formation: "4-4-2",
          eleven,
          slot_positions: NATURALS.map(([, position]) => position),
          substitutes: ["f2"],
          reserves: [],
        };
      }
      return undefined;
    });
    render(
      <SquadTab
        gameState={state}
        managerId="mgr1"
        onSelectPlayer={vi.fn()}
        onGameUpdate={vi.fn()}
      />,
    );
    await act(async () => {}); // the squad and the lineup have answered

    fireEvent.click(screen.getByRole("combobox", { name: "common.status" }));
    fireEvent.click(screen.getByRole("option", { name: "preMatch.startingXI" }));

    await waitFor(() => expect(screen.getByText("Bench DM")).toBeInTheDocument());
    expect(screen.queryByText("F2")).not.toBeInTheDocument();
    expect(screen.getByText("GK1")).toBeInTheDocument();
  });
});
