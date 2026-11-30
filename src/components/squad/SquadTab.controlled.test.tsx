import { fireEvent, render, screen } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { GameStateData, PlayerData, TeamData } from "../../store/gameStore";
import { createPlayer, createSeasonContext } from "../../test-utils/factories";
import SquadTab from "./SquadTab";

/**
 * The filters a roster is given by its owner (the dashboard keeps them, so that a visit to a
 * player's profile and back does not clear them). Its own file, so that `SquadTab.test.tsx`, which is
 * already over the size ceiling, does not grow; the setup here is the small part of that file's
 * setup which the test needs.
 */

// The backend's answers, stood in for by the shared canned hooks, as in SquadTab.test.tsx.
const familiarityPlayers = vi.hoisted(() => new Map<string, unknown>());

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

const STARTING_XI = ["gk1", "d1", "d2", "d3", "d4", "m1", "m2", "m3", "m4", "f1", "f2"];

const makePlayer = (
  id: string,
  position: string,
  overrides: Partial<PlayerData> = {},
): PlayerData => {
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

const makeTeam = (): TeamData => ({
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
  training_focus: "General",
  training_intensity: "Balanced",
  training_schedule: "Balanced",
  founded_year: 1900,
  colors: { primary: "#00ff00", secondary: "#ffffff" },
  starting_xi_ids: STARTING_XI,
  form: [],
  history: [],
});

const makeGameState = (): GameStateData => ({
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
  teams: [makeTeam()],
  players: [
    makePlayer("gk1", "Goalkeeper"),
    makePlayer("d1", "Center Back"),
    makePlayer("d2", "Defender"),
    makePlayer("d3", "Defender"),
    makePlayer("d4", "Defender"),
    makePlayer("m1", "Midfielder"),
    makePlayer("m2", "Midfielder"),
    makePlayer("m3", "Midfielder"),
    makePlayer("m4", "Midfielder"),
    makePlayer("f1", "Forward"),
    makePlayer("f2", "Forward"),
    makePlayer("d5", "Defender", { match_name: "Bench DEF" }),
  ],
  staff: [],
  messages: [],
  news: [],
  league: null,
  scouting_assignments: [],
  board_objectives: [],
});

describe("SquadTab filters given by an owner", () => {
  const mockedInvoke = vi.mocked(invoke);

  beforeEach(() => {
    mockedInvoke.mockReset();
  });

  /**
   * Given filters the owner keeps outside the roster, as the Dashboard does, so a visit to a
   *       player's profile and back does not clear them
   * When the manager changes one
   * Then the roster lists what the given filters select, and reports the new filters back rather
   *      than keeping a copy that would be lost with the roster.
   */
  it("lists by the filter state it is given and reports every change back", async () => {
    const onChange = vi.fn();
    const state = makeGameState();
    mockedInvoke.mockResolvedValueOnce(
      state.players.filter((player) => player.team_id === "team1"),
    );

    render(
      <SquadTab
        gameState={state}
        managerId="mgr1"
        onSelectPlayer={vi.fn()}
        onGameUpdate={vi.fn()}
        filterControl={{
          value: { playerSearch: "", positionFilter: "All", statusFilter: "xi" },
          onChange,
        }}
      />,
    );

    expect(await screen.findByRole("row", { name: /GK1/ })).toBeInTheDocument();
    expect(screen.queryByText("Bench DEF")).toBeNull();

    fireEvent.change(screen.getByLabelText("common.search"), { target: { value: "mid" } });
    expect(onChange).toHaveBeenCalledWith({
      playerSearch: "mid",
      positionFilter: "All",
      statusFilter: "xi",
    });
  });
});
