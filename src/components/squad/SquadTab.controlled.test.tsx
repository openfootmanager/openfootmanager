import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { GameStateData, PlayerData, TeamData } from "../../store/gameStore";
import { createPlayer, createSeasonContext, defaultTeamTraining } from "../../test-utils/factories";
import { useSettingsStore } from "../../store/settingsStore";
import SquadTab from "./SquadTab";
import {
  DEFAULT_SQUAD_ROSTER_FILTERS,
  EMPTY_SQUAD_LIST_QUERY,
  type SquadRosterFilters,
} from "./SquadRosterView.state";

/**
 * The filters a roster is given by its owner (the dashboard keeps them, so that a visit to a
 * player's profile and back does not clear them). Its own file, so that `SquadTab.test.tsx`, which is
 * already over the size ceiling, does not grow; the setup here is the small part of that file's
 * setup which the test needs.
 */

// The backend's answers, stood in for by the shared canned hooks, as in SquadTab.test.tsx.
const familiarityPlayers = vi.hoisted(() => new Map<string, unknown>());

import { squadPageFor } from "./SquadTab.testMocks";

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
  ...defaultTeamTraining,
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

/**
 * The owner of the filters, as the Dashboard is: it keeps them, hands them to the roster, takes
 * every change the roster reports back, and can change them on its own (the button).
 */
function FilterOwner({
  state,
  initial,
  onReported,
}: {
  state: GameStateData;
  initial: SquadRosterFilters;
  onReported: (filters: SquadRosterFilters) => void;
}) {
  const [filters, setFilters] = useState(initial);
  return (
    <>
      <button type="button" onClick={() => setFilters(DEFAULT_SQUAD_ROSTER_FILTERS)}>
        Owner clears the filters
      </button>
      <SquadTab
        gameState={state}
        managerId="mgr1"
        onSelectPlayer={vi.fn()}
        onGameUpdate={vi.fn()}
        filterControl={{
          value: filters,
          onChange: (next) => {
            onReported(next);
            setFilters(next);
          },
        }}
      />
    </>
  );
}

describe("SquadTab filters given by an owner", () => {
  const mockedInvoke = vi.mocked(invoke);

  beforeEach(() => {
    mockedInvoke.mockReset();
  });

  const answerSquad = (state: ReturnType<typeof makeGameState>) => {
    const own = state.players.filter((player) => player.team_id === "team1");
    mockedInvoke.mockImplementation(async (command, args) =>
      command === "get_squad" ? own : (squadPageFor(command, args, own) ?? undefined),
    );
  };

  /**
   * Given an owner that keeps the filters outside the roster, as the Dashboard does, so a visit to
   *       a player's profile and back does not clear them
   * When the manager changes one
   * Then the roster reports the new filters back, and lists what the owner then gives it, not a
   *      copy of its own.
   */
  it("lists by the filter state it is given and reports every change back", async () => {
    const onReported = vi.fn();
    const state = makeGameState();
    answerSquad(state);

    render(
      <FilterOwner
        state={state}
        initial={{ query: EMPTY_SQUAD_LIST_QUERY, statusFilter: "xi" }}
        onReported={onReported}
      />,
    );

    expect(await screen.findByRole("row", { name: /GK1/ })).toBeInTheDocument();
    expect(screen.getByRole("row", { name: /M1/ })).toBeInTheDocument();
    expect(screen.queryByText("Bench DEF")).toBeNull();

    fireEvent.change(screen.getByLabelText("players.searchPlaceholder"), {
      target: { value: "gk" },
    });

    expect(onReported).toHaveBeenCalledWith({
      query: { ...EMPTY_SQUAD_LIST_QUERY, search: "gk" },
      statusFilter: "xi",
    });
    await waitFor(() => expect(screen.queryByRole("row", { name: /M1/ })).toBeNull());
    expect(screen.getByRole("row", { name: /GK1/ })).toBeInTheDocument();
  });

  /**
   * Given a roster narrowed by an owner's filters (the starting XI, searched for "gk")
   * When the owner changes them on its own: back to all players and an empty search
   * Then the roster follows, and lists the bench defender again: it does not keep the filters it
   *      was first given.
   */
  it("follows the owner when the owner changes the filters on its own", async () => {
    const state = makeGameState();
    answerSquad(state);

    render(
      <FilterOwner
        state={state}
        initial={{ query: { ...EMPTY_SQUAD_LIST_QUERY, search: "gk" }, statusFilter: "xi" }}
        onReported={vi.fn()}
      />,
    );
    expect(await screen.findByRole("row", { name: /GK1/ })).toBeInTheDocument();
    expect(screen.queryByText("Bench DEF")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Owner clears the filters" }));

    expect(await screen.findByText("Bench DEF")).toBeInTheDocument();
    expect(screen.getByRole("row", { name: /M1/ })).toBeInTheDocument();
  });
});

describe("the squad list's attribute columns", () => {
  beforeEach(() => {
    vi.mocked(invoke).mockReset();
    vi.mocked(invoke).mockImplementation(async () => null);
    useSettingsStore.setState(useSettingsStore.getInitialState());
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  /** Three players level or not on pace, whose order by each attribute and by position differ. */
  const SKILLS: Record<string, { pace: number; dribbling: number }> = {
    D1: { pace: 85, dribbling: 40 },
    M1: { pace: 60, dribbling: 90 },
    F1: { pace: 85, dribbling: 80 },
  };
  const CONTRACT_ENDS: Record<string, string> = {
    M1: "2027-06-30",
    F1: "2028-06-30",
    D1: "2029-06-30",
  };
  const renderSquad = (
    chosen: string[] = [],
    { contracts, ...everybody }: { contracts?: boolean; dribbling?: number } = {},
  ) => {
    const { settings } = useSettingsStore.getState();
    useSettingsStore.setState({ settings: { ...settings, squad_attribute_columns: chosen } });
    const game = makeGameState();
    for (const player of game.players) {
      const skills = SKILLS[player.match_name] ?? { pace: 30, dribbling: 30 };
      player.attributes = { ...createPlayer().attributes, ...skills, ...everybody };
      if (contracts) player.contract_end = CONTRACT_ENDS[player.match_name] ?? "2030-06-30";
    }
    render(<SquadTab gameState={game} managerId="mgr1" onSelectPlayer={vi.fn()} />);
  };
  const openColumns = () => fireEvent.click(screen.getByRole("button", { name: "squad.columns" }));
  const header = (attribute: string) =>
    screen.queryByRole("columnheader", { name: `common.attributes.${attribute}` });
  const sortBy = (attribute: string) =>
    fireEvent.click(screen.getByRole("button", { name: `common.attributes.${attribute}` }));
  /** The three players' names in the order the rows have them. */
  const order = () =>
    screen
      .getAllByRole("button", { name: /^(D1|M1|F1)$/ })
      .map((button) => button.getAttribute("aria-label"));
  const byPositionHeader = () => screen.getByRole("columnheader", { name: /squad.pos/ });

  /**
   * Given the squad list as it opens
   * When the user asks for the pace column
   * Then the list has it with each player's own pace, and the choice is written with the settings.
   */
  it("shows an attribute the user asks for and keeps the choice", async () => {
    renderSquad();
    expect(header("pace")).not.toBeInTheDocument();

    openColumns();
    fireEvent.click(screen.getByRole("checkbox", { name: "common.attributes.pace" }));

    const column = screen.getAllByRole("columnheader").indexOf(header("pace") as HTMLElement);
    const paceOf = (name: RegExp) =>
      within(screen.getByRole("row", { name })).getAllByRole("cell")[column].textContent;
    expect(paceOf(/\bD1\b/)).toBe("85");
    expect(paceOf(/\bM1\b/)).toBe("60");
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("save_settings", {
        settings: expect.objectContaining({ squad_attribute_columns: ["pace"] }),
      }),
    );
  });

  /**
   * Given pace and dribbling columns
   * When the list is sorted by dribbling and then by pace
   * Then the fastest come first, with the better dribbler ahead among the equally fast.
   */
  it("sorts by a column and keeps the one before it among the players level", () => {
    renderSquad(["pace", "dribbling"]);
    expect(order()).toEqual(["D1", "M1", "F1"]);

    sortBy("dribbling");
    expect(order()).toEqual(["M1", "F1", "D1"]);

    sortBy("pace");
    expect(order()).toEqual(["F1", "D1", "M1"]);
  });

  /**
   * Given a list sorted by a pace column
   * When the user takes that column away
   * Then the list is back in its first order, not in one no header tells of.
   */
  it("goes back to its first order when the column it is sorted by goes", () => {
    renderSquad(["pace"]);
    sortBy("pace");
    expect(header("pace")).toHaveAttribute("aria-sort", "descending");

    openColumns();
    fireEvent.click(screen.getByRole("checkbox", { name: "common.attributes.pace" }));

    expect(byPositionHeader()).toHaveAttribute("aria-sort", "ascending");
    expect(order()).toEqual(["D1", "M1", "F1"]);
  });

  /**
   * Given a list sorted by a pace column that the user then took away
   * When the user asks for the column again
   * Then the list stays in its first order until it is sorted anew.
   */
  it("does not take up an old sort again when its column comes back", () => {
    renderSquad(["pace"]);
    sortBy("pace");
    openColumns();
    const pace = screen.getByRole("checkbox", { name: "common.attributes.pace" });

    fireEvent.click(pace);
    fireEvent.click(pace);

    expect(header("pace")).toBeInTheDocument();
    expect(byPositionHeader()).toHaveAttribute("aria-sort", "ascending");
    expect(order()).toEqual(["D1", "M1", "F1"]);
  });

  /**
   * Given a list sorted by dribbling, its level players still in the pace order chosen before
   * When the pace column is taken away and asked for again
   * Then pace no longer orders the level ones.
   */
  it("does not break ties again by a column that went and came back", () => {
    renderSquad(["pace", "dribbling"], { dribbling: 50 });
    sortBy("pace");
    sortBy("pace");
    sortBy("dribbling");
    expect(order()).toEqual(["M1", "D1", "F1"]);
    openColumns();
    const pace = screen.getByRole("checkbox", { name: "common.attributes.pace" });

    fireEvent.click(pace);
    fireEvent.click(pace);

    expect(header("dribbling")).toHaveAttribute("aria-sort", "descending");
    expect(order()).toEqual(["D1", "M1", "F1"]);
  });

  /**
   * Given a pace column whose choice is still being saved, and the list sorted by it
   * When the save fails and the settings put the earlier choice back
   * Then the list is back in its first order, though the user took no column away.
   */
  it("goes back to its first order when the choice of its column is not saved", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    let failSave = () => {};
    renderSquad();
    vi.mocked(invoke).mockImplementation((command) =>
      command === "save_settings"
        ? new Promise((_resolve, reject) => {
            failSave = () => reject(new Error("disk full"));
          })
        : Promise.resolve(null),
    );
    openColumns();
    fireEvent.click(screen.getByRole("checkbox", { name: "common.attributes.pace" }));
    fireEvent.click(screen.getAllByRole("button", { name: "common.close" })[0]);
    sortBy("pace");
    expect(order()).toEqual(["D1", "F1", "M1"]);

    await act(async () => failSave());

    expect(header("pace")).not.toBeInTheDocument();
    expect(byPositionHeader()).toHaveAttribute("aria-sort", "ascending");
    expect(order()).toEqual(["D1", "M1", "F1"]);
  });

  /**
   * Given the columns' dialog with a choice made
   * When the user clears it from the keyboard
   * Then the focus stays on Clear, now unavailable, so the next Tab goes on to Close.
   */
  it("keeps the focus on Clear once there is nothing left to clear", async () => {
    const user = userEvent.setup();
    renderSquad(["pace"]);
    openColumns();
    const dialog = within(screen.getByRole("dialog"));
    const clear = dialog.getByRole("button", { name: "common.clear" });

    clear.focus();
    await user.keyboard("{Enter}");

    expect(dialog.getByRole("checkbox", { name: "common.attributes.pace" })).not.toBeChecked();
    expect(clear).toHaveAttribute("aria-disabled", "true");
    expect(clear).toHaveFocus();
    await user.tab();
    expect(dialog.getAllByRole("button", { name: "common.close" })).toContain(
      document.activeElement,
    );
  });

  const tableIsWide = (width: number) => {
    vi.stubGlobal(
      "ResizeObserver",
      class {
        observe(): void {}
        disconnect(): void {}
      },
    );
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({ width } as DOMRect);
  };

  /**
   * Given a table with room for the three attributes chosen but not for the contract
   * When the user sorts by contract from the control above the table, then turns the order round
   * Then the list follows both times, though the contract has no header to press.
   */
  it("sorts by a column of its own that does not fit, and turns its order round", () => {
    tableIsWide(62 * 16);
    renderSquad(["pace", "passing", "vision"], { contracts: true });
    expect(header("pace")).not.toHaveClass("hidden");
    expect(screen.getByRole("columnheader", { name: "common.contract" })).toHaveClass("hidden");

    fireEvent.click(screen.getByRole("combobox", { name: "common.sortBy" }));
    fireEvent.click(screen.getByRole("option", { name: "common.contract" }));
    const first = order();
    fireEvent.click(screen.getByRole("button", { name: /common\.(sort|asc|desc)/ }));

    expect(first).toEqual(["M1", "F1", "D1"]);
    expect(order()).toEqual(["D1", "F1", "M1"]);
  });

  /**
   * Given a table too narrow for any attribute, with pace chosen
   * When the user sorts by pace
   * Then the sort control that stands in for the header orders the list.
   */
  it("sorts by pace when the column does not fit", () => {
    tableIsWide(640);
    renderSquad(["pace"]);

    fireEvent.click(screen.getByRole("combobox", { name: "common.sortBy" }));
    fireEvent.click(screen.getByRole("option", { name: "common.attributes.pace" }));

    expect(order()).toEqual(["D1", "F1", "M1"]);
  });

  /** Given a folded pace column, when the manager opens M1's details, then his pace is revealed. */
  it("shows the folded pace value only after opening the player's details", () => {
    tableIsWide(640);
    renderSquad(["pace"]);
    const row = within(screen.getByRole("row", { name: /\bM1\b/ }));
    expect(header("pace")).toHaveClass("hidden");
    expect(row.getByRole("cell", { name: "60" })).toHaveClass("hidden");
    const toggle = row.getByRole("button", { name: "common.detailsFor" });
    const details = document.getElementById(toggle.getAttribute("aria-controls") ?? "");
    expect(toggle).toHaveAttribute("aria-expanded", "false");
    expect(details).not.toBeVisible();

    fireEvent.click(toggle);

    expect(toggle).toHaveAttribute("aria-expanded", "true");
    expect(details).toBeVisible();
    expect(details).toHaveTextContent("common.attributes.pace60");
  });
});
