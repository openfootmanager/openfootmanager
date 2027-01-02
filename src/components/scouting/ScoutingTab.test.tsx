import { i18nReady } from "../../i18n";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

import type {
  GamePlayerData,
  GameStateData,
  PlayerData,
  ScoutingAssignment,
  StaffData,
  YouthScoutingAssignment,
} from "../../store/gameStore";
import { useGameStore } from "../../store/gameStore";
import { DEFAULT_CURRENCY, useSettingsStore } from "../../store/settingsStore";
import { marketPageOf } from "../transfers/TransfersTab.testFixtures";
import PlayersListTab from "../players/PlayersListTab";
import ScoutingTab from "./ScoutingTab";
import { createSeasonContext, createTeam } from "../../test-utils/factories";

beforeAll(async () => {
  await i18nReady;
});

const invokeMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

vi.mock("../../utils/backendI18n", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../utils/backendI18n")>()),
  resolveBackendError: (error: unknown) => (error instanceof Error ? error.message : String(error)),
}));

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, params?: Record<string, string | number>) => {
      if (key === "scouting.title") return "Scouting";
      if (key === "scouting.scouts") return "Scouts";
      if (key === "scouting.activeAssignments") return "Active Assignments";
      if (key === "scouting.freeSlots") return "Free Slots";
      if (key === "scouting.activeScoutingAssignments") return "Active Scouting Assignments";
      if (key === "scouting.yourScouts") return "Your Scouts";
      if (key === "scouting.noScouts") return "No scouts";
      if (key === "scouting.noScoutsHint") return "Hire a scout first";
      if (key === "scouting.youthRecruitment") return "Youth Recruitment";
      if (key === "scouting.youthRecruitmentHint") {
        return "Use a scout to search for academy prospects.";
      }
      if (key === "scouting.youthTargetLabel") return "Youth target";
      if (key === "scouting.youthAnyPosition") return "Any position";
      if (key === "scouting.startYouthSearch") return "Start youth search";
      if (key === "scouting.activeYouthSearches") {
        return `${params?.count} active youth searches`;
      }
      if (key === "scouting.noYouthSearches") return "No youth searches running";
      if (key === "scouting.youthProspectSearch") return "Youth prospect search";
      if (key === "scouting.youthSearchScoutLabel") return "Scout";
      if (key === "scouting.youthSearchRegionLabel") return "Region";
      if (key === "scouting.youthSearchObjectiveLabel") return "Objective";
      if (key === "scouting.selectScout") return "Select scout";
      if (key === "scouting.regionDomestic") return "Domestic";
      if (key === "scouting.regionInternational") return "International";
      if (key === "scouting.objectiveBalanced") return "Balanced";
      if (key === "scouting.objectiveHighPotential") return "High potential";
      if (key === "scouting.objectiveReadySoon") return "Ready soon";
      if (key === "scouting.cancelSearch") return "Cancel";
      if (key === "scouting.reassignSearch") return "Reassign";
      if (key === "scouting.noAlternateScout") return "No alternate scout";
      if (key === "inbox.responded") return "Responded";
      if (key === "scouting.findPlayers") return "Find Players";
      if (key === "scouting.searchPlaceholder") return "Search players";
      if (key === "scouting.player") return "Player";
      if (key === "scouting.pos") return "Pos";
      if (key === "scouting.age") return "Age";
      if (key === "scouting.team") return "Team";
      if (key === "scouting.value") return "Value";
      if (key === "scouting.action") return "Action";
      if (key === "scouting.scoutBtn") return "Scout";
      if (key === "scouting.scoutingInProgress") return "Scouting in progress";
      if (key === "scouting.noScoutsFree") return "No scouts free";
      if (key === "scouting.noPlayersFound") return "No players found";
      if (key === "scouting.slots") return "slots";
      if (key === "scouting.judgingAbility") return "Judging Ability";
      if (key === "scouting.judgingPotential") return "Judging Potential";
      if (key === "scouting.scoutLabel") return params?.name ? `Scout ${params.name}` : "Scout ";
      if (key === "scouting.daysLeft") return `${params?.days} days left`;
      if (key === "common.all") return "All";
      if (key === "common.positions.Defender") return "Defender";
      if (key === "common.positions.Midfielder") return "Midfielder";
      if (key === "common.positions.Forward") return "Forward";
      if (key === "common.freeAgent") return "Free Agent";
      if (key === "common.viewTeam") return "View team";
      if (key === "squad.viewProfile") return "View profile";
      if (key === "transfers.makeBid") return "Make Transfer Bid";
      if (key === "transfers.bidAmount") return "Bid Amount";
      if (key === "transfers.submitBid") return "Submit Bid";
      if (key === "transfers.close") return "Close";
      if (key === "transfers.playerValue") return `Value: ${params?.value}`;
      if (key === "transfers.bidImpactTitle") return "Projected impact";
      if (key === "transfers.bidImpactTransferBudget") {
        return `Transfer budget ${params?.before} -> ${params?.after}`;
      }
      if (key === "transfers.bidImpactBalance") {
        return `Club balance ${params?.before} -> ${params?.after}`;
      }
      if (key === "transfers.bidImpactWagePressure") {
        return `Projected wage budget usage ${params?.percent}%`;
      }
      if (key === "transfers.negotiationPulse") return "Negotiation pulse";
      if (key === "transfers.negotiationRound") return `Round ${params?.count}`;
      if (key === "transfers.negotiationPatience") return "Patience";
      if (key === "transfers.negotiationTension") return "Tension";
      if (key === "transfers.bidCountered") return "Bid countered";
      return key;
    },
    i18n: { language: "en" },
  }),
}));

function createPlayer(overrides: Partial<PlayerData> = {}): PlayerData {
  return {
    id: "player-1",
    match_name: "J. Smith",
    full_name: "John Smith",
    date_of_birth: "2000-01-01",
    nationality: "GB",
    position: "Forward",
    natural_position: "Forward",
    alternate_positions: [],
    training_focus: null,
    attributes: {
      pace: 60,
      stamina: 60,
      strength: 60,
      agility: 60,
      passing: 60,
      shooting: 60,
      tackling: 60,
      dribbling: 60,
      defending: 60,
      positioning: 60,
      vision: 60,
      decisions: 60,
      composure: 60,
      aggression: 60,
      teamwork: 60,
      leadership: 60,
      handling: 20,
      reflexes: 20,
      aerial: 60,
    },
    condition: 80,
    morale: 75,
    injury: null,
    team_id: "team-2",
    retired: false,
    contract_end: "2027-06-30",
    wage: 12000,
    market_value: 350000,
    stats: {
      appearances: 0,
      goals: 0,
      assists: 0,
      clean_sheets: 0,
      yellow_cards: 0,
      red_cards: 0,
      avg_rating: 0,
      minutes_played: 0,
    },
    career: [],
    transfer_listed: false,
    loan_listed: false,
    transfer_offers: [],
    traits: [],
    ...overrides,
  };
}

function createScout(overrides: Partial<StaffData> = {}): StaffData {
  return {
    id: "staff-1",
    first_name: "Sam",
    last_name: "Scout",
    display_name: "Sam Scout",
    date_of_birth: "1985-01-01",
    nationality: "GB",
    role: "Scout",
    attributes: {
      coaching: 20,
      judgingAbility: 65,
      judgingPotential: 70,
      physiotherapy: 10,
    },
    team_id: "team-1",
    specialization: null,
    wage: 1000,
    contract_end: "2027-06-30",
    ...overrides,
  };
}

function createGameState(options?: {
  scouts?: StaffData[];
  assignments?: ScoutingAssignment[];
  youthAssignments?: YouthScoutingAssignment[];
  players?: PlayerData[];
}): GameStateData {
  return {
    season_context: createSeasonContext(),
    clock: {
      current_date: "2026-08-10T00:00:00Z",
      start_date: "2026-07-01T00:00:00Z",
    },
    manager: {
      display_name: "Jane Doe",
      id: "manager-1",
      first_name: "Jane",
      last_name: "Doe",
      date_of_birth: "1980-01-01",
      nationality: "GB",
      reputation: 50,
      satisfaction: 50,
      fan_approval: 50,
      team_id: "team-1",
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
    teams: [
      createTeam(),
      createTeam({ id: "team-2", name: "Beta FC", short_name: "BET", manager_id: "manager-2" }),
    ],
    players: options?.players ?? [createPlayer()],
    staff: options?.scouts ?? [],
    messages: [],
    news: [],
    league: null,
    scouting_assignments: options?.assignments ?? [],
    youth_scouting_assignments: options?.youthAssignments ?? [],
    board_objectives: [],
  };
}

describe("ScoutingTab", () => {
  // What the backend answers `get_players_page` with, and the other commands' canned answers; each
  // test that shows rows or calls a command says so. Nothing here filters players.
  let marketPlayers: GamePlayerData[] = [];
  let answers: Map<string, unknown>;
  const answer = (command: string, value: unknown) => answers.set(command, value);
  beforeEach(() => {
    // Each test is a career of its own: what a list was asked is kept with the career.
    useGameStore.getState().clearGame();
    invokeMock.mockReset();
    marketPlayers = [];
    answers = new Map();
    invokeMock.mockImplementation(async (command: string) => {
      const canned = answers.get(command);
      if (canned instanceof Error) throw canned;
      if (canned !== undefined) return canned;
      return command === "get_players_page" ? marketPageOf(marketPlayers) : undefined;
    });
  });

  it("renders the no-scouts empty state", () => {
    render(<ScoutingTab gameState={createGameState()} onGameUpdate={vi.fn()} />);

    expect(screen.getByText("No scouts")).toBeInTheDocument();
    expect(screen.getByText("Hire a scout first")).toBeInTheDocument();
  });

  it("renders the youth recruitment card when scouts are available", () => {
    render(
      <ScoutingTab
        gameState={createGameState({ scouts: [createScout()] })}
        onGameUpdate={vi.fn()}
      />,
    );

    expect(screen.getByText("Youth Recruitment")).toBeInTheDocument();
    expect(screen.getByText("No youth searches running")).toBeInTheDocument();
  });

  /**
   * Given a club with two scouts, one of them watching a player
   * When the scouting page opens
   * Then it counts one search of the two the club may run at once
   */
  it("shows how many searches the club's scouts may run at once", () => {
    render(
      <ScoutingTab
        gameState={createGameState({
          scouts: [createScout(), createScout({ id: "staff-2" })],
          assignments: [
            { id: "a1", scout_id: "staff-1", player_id: "player-1", days_remaining: 3 },
          ],
        })}
        onGameUpdate={vi.fn()}
      />,
    );

    expect(screen.getByText("1 / 2")).toBeInTheDocument();
  });

  it("sends a scout assignment and forwards the updated state", async () => {
    const updatedState = createGameState();
    const onGameUpdate = vi.fn();
    answer("send_scout", updatedState);
    const state = createGameState({ scouts: [createScout()] });
    marketPlayers = state.players;

    render(<ScoutingTab gameState={state} onGameUpdate={onGameUpdate} />);

    fireEvent.click(await screen.findByRole("button", { name: /Scout/i }));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("send_scout", {
        careerToken: 0,
        scoutId: "staff-1",
        playerId: "player-1",
      });
      expect(onGameUpdate).toHaveBeenCalledWith(updatedState);
    });
  });

  /**
   * Given a player a scout is already watching, whom the backend still lists
   * When the search shows him
   * Then his row says scouting is in progress instead of offering another scout.
   */
  it("lists a player already being scouted, marked as in progress", async () => {
    const state = createGameState({
      scouts: [createScout()],
      assignments: [{ id: "a1", scout_id: "staff-1", player_id: "player-1", days_remaining: 3 }],
    });
    marketPlayers = state.players;

    render(<ScoutingTab gameState={state} onGameUpdate={vi.fn()} />);

    const table = within(await screen.findByRole("table"));
    expect(table.getByText("Scouting in progress")).toBeInTheDocument();
    expect(table.queryByRole("button", { name: "Scout" })).not.toBeInTheDocument();
  });

  it("shows scout assignment errors inline in the player search card", async () => {
    const consoleErrorSpy = vi.spyOn(console, "error").mockImplementation(() => {});
    const state = createGameState({ scouts: [createScout()] });
    marketPlayers = state.players;
    answer("send_scout", new Error("Scout is already assigned to another scouting task."));
    try {
      render(<ScoutingTab gameState={state} onGameUpdate={vi.fn()} />);

      fireEvent.click(await screen.findByRole("button", { name: /Scout/i }));

      await waitFor(() => {
        expect(screen.getByRole("alert")).toHaveTextContent(
          "Scout is already assigned to another scouting task.",
        );
      });
    } finally {
      consoleErrorSpy.mockRestore();
    }
  });

  /**
   * Given a club with a scout and the search card open
   * When a minimum age is typed
   * Then the backend is asked for the scoutable scope with that bound, on the first page: the card
   *      holds no filtering rule of its own.
   */
  it("asks the backend for the scoutable scope with the typed filters", async () => {
    render(
      <ScoutingTab
        gameState={createGameState({ scouts: [createScout()] })}
        onGameUpdate={vi.fn()}
      />,
    );
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "get_players_page",
        expect.objectContaining({
          query: expect.objectContaining({ scope: "scoutable", sort_key: "ovr", page_size: 20 }),
        }),
      );
    });

    fireEvent.change(screen.getByLabelText("players.filterAgeMin"), { target: { value: "19" } });

    await waitFor(() => {
      expect(invokeMock).toHaveBeenLastCalledWith(
        "get_players_page",
        expect.objectContaining({
          query: expect.objectContaining({ scope: "scoutable", age_min: 19, page: 1 }),
        }),
      );
    });
  });

  /**
   * Given the backend reports more scoutable players than one page holds
   * When the next page is pressed
   * Then the backend is asked for page 2.
   */
  it("asks the backend for the next page", async () => {
    const state = createGameState({ scouts: [createScout()] });
    marketPlayers = state.players;
    answer("get_players_page", { ...marketPageOf(state.players), total: 45 });

    render(<ScoutingTab gameState={state} onGameUpdate={vi.fn()} />);
    fireEvent.click(await screen.findByRole("button", { name: /next/i }));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenLastCalledWith(
        "get_players_page",
        expect.objectContaining({ query: expect.objectContaining({ page: 2 }) }),
      );
    });
  });

  /**
   * Given a search sorted by value from the table's header, on its second page
   * When a player's profile takes the tab's place and the tab is opened again
   * Then it asks for the same page of the same search.
   */
  it("finds the search as it was left after a visit to a profile", async () => {
    const tab = (
      <ScoutingTab
        gameState={createGameState({ scouts: [createScout()] })}
        onGameUpdate={vi.fn()}
      />
    );
    answer("get_players_page", { ...marketPageOf([createPlayer()]), total: 45 });
    const { unmount } = render(tab);
    fireEvent.click(await screen.findByRole("button", { name: "Value" }));
    fireEvent.click(await screen.findByRole("button", { name: "scouting.nextPage" }));
    unmount();
    invokeMock.mockClear();

    render(tab);

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith(
        "get_players_page",
        expect.objectContaining({
          query: expect.objectContaining({ sort_key: "value", sort_asc: false, page: 2 }),
        }),
      ),
    );
    expect(screen.getByRole("columnheader", { name: "Value" })).toHaveAttribute(
      "aria-sort",
      "descending",
    );
  });

  /** The search table's header of this name, and the last query the backend was asked. */
  const header = (name: string) => screen.getByRole("columnheader", { name });
  const press = (name: string) => fireEvent.click(within(header(name)).getByRole("button"));
  const lastQuery = () =>
    invokeMock.mock.calls.filter(([command]) => command === "get_players_page").pop()?.[1].query;

  describe("with amounts read in pounds", () => {
    beforeEach(() =>
      useSettingsStore.setState({ currency: { code: "GBP", symbol: "£", exchange_rate: 0.86 } }),
    );
    afterEach(() => useSettingsStore.setState({ currency: DEFAULT_CURRENCY }));

    /**
     * Given the scouting search
     * When a greatest value is typed in pounds
     * Then the backend is asked for the scoutable players up to it, in euros.
     */
    it("asks the backend for the scoutable players up to the value typed", async () => {
      render(
        <ScoutingTab
          gameState={createGameState({ scouts: [createScout()] })}
          onGameUpdate={vi.fn()}
        />,
      );

      fireEvent.change(screen.getByRole("spinbutton", { name: "players.filterValueMax (£)" }), {
        target: { value: "2580000" },
      });

      await waitFor(() =>
        expect(lastQuery()).toMatchObject({ scope: "scoutable", value_max: 3_000_000, page: 1 }),
      );
    });
  });

  /**
   * Given the scouting table
   * When a column's header is pressed
   * Then the backend is asked for that column, a name from A to Z and the rest from the highest,
   *      and the header says so.
   */
  it.each([
    ["Player", "name", true],
    ["Pos", "position", false],
    ["Age", "age", false],
    ["Team", "team", false],
    ["Value", "value", false],
  ])("sorts by the %s header", async (label, sort_key, sort_asc) => {
    render(
      <ScoutingTab
        gameState={createGameState({ scouts: [createScout()] })}
        onGameUpdate={vi.fn()}
      />,
    );
    press(label);
    await waitFor(() => expect(lastQuery()).toMatchObject({ sort_key, sort_asc }));
    expect(header(label)).toHaveAttribute("aria-sort", sort_asc ? "ascending" : "descending");
  });

  /**
   * Given the scouting table
   * When the Player header is pressed twice
   * Then the backend is asked for the names from A to Z and then from Z to A, and the header says
   *      each.
   */
  it("turns the order round when the same header is pressed again", async () => {
    render(
      <ScoutingTab
        gameState={createGameState({ scouts: [createScout()] })}
        onGameUpdate={vi.fn()}
      />,
    );
    press("Player");
    await waitFor(() => expect(lastQuery()).toMatchObject({ sort_key: "name", sort_asc: true }));
    expect(header("Player")).toHaveAttribute("aria-sort", "ascending");
    press("Player");
    await waitFor(() => expect(lastQuery()).toMatchObject({ sort_key: "name", sort_asc: false }));
    expect(header("Player")).toHaveAttribute("aria-sort", "descending");
  });

  /**
   * Given the second page of a search
   * When a sort by value fails, and then one by age is answered
   * Then the failure is told in place of the earlier rows and page count, without claiming that
   *      nobody matches, and the answer brings the rows back and takes the message away.
   */
  it("shows no rows under a sort that failed, and recovers with the next answer", async () => {
    const state = createGameState({ scouts: [createScout()] });
    const page = { ...marketPageOf(state.players), total: 45 };
    answer("get_players_page", page);
    render(<ScoutingTab gameState={state} onGameUpdate={vi.fn()} />);
    fireEvent.click(await screen.findByRole("button", { name: "scouting.nextPage" }));
    await screen.findByText("John Smith");

    answer("get_players_page", new Error("The search failed"));
    press("Value");

    expect(await screen.findByRole("alert")).toHaveTextContent("The search failed");
    expect(screen.queryByText("John Smith")).toBeNull();
    expect(screen.queryByRole("button", { name: "scouting.nextPage" })).toBeNull();
    expect(screen.queryByText("No players found")).toBeNull();

    answer("get_players_page", page);
    press("Age");

    expect(await screen.findByText("John Smith")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(header("Age")).toHaveAttribute("aria-sort", "descending");
  });

  /**
   * Given the first page of a search
   * When the second one fails, and the user goes back
   * Then no rows, range or empty result are claimed for the page that failed, and the way back is
   *      still there.
   */
  it("keeps the way back to the page before when a page fails", async () => {
    const state = createGameState({ scouts: [createScout()] });
    const page = { ...marketPageOf(state.players), total: 45 };
    answer("get_players_page", page);
    render(<ScoutingTab gameState={state} onGameUpdate={vi.fn()} />);
    await screen.findByText("John Smith");

    answer("get_players_page", new Error("The search failed"));
    fireEvent.click(screen.getByRole("button", { name: "scouting.nextPage" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("The search failed");
    expect(screen.queryByText("John Smith")).toBeNull();
    expect(screen.queryByText("No players found")).toBeNull();
    expect(screen.queryByText(/scouting\.showingRange|of 45/)).toBeNull();

    answer("get_players_page", page);
    fireEvent.click(screen.getByRole("button", { name: "scouting.previousPage" }));

    expect(await screen.findByText("John Smith")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(invokeMock).toHaveBeenLastCalledWith(
      "get_players_page",
      expect.objectContaining({ query: expect.objectContaining({ page: 1 }) }),
    );
  });

  /**
   * Given a search kept from before
   * When the tab opens on it and the backend fails
   * Then the failure is told, not that nobody matches.
   */
  it("does not say nobody matches when the search it opens with fails", async () => {
    answer("get_players_page", new Error("The search failed"));
    render(
      <ScoutingTab
        gameState={createGameState({ scouts: [createScout()] })}
        onGameUpdate={vi.fn()}
      />,
    );
    expect(await screen.findByRole("alert")).toHaveTextContent("The search failed");
    expect(screen.queryByText("No players found")).toBeNull();
  });

  /**
   * Given a search left in the Players list
   * When the Scouting tab is opened, searched and left, and the Players list opened again
   * Then Scouting starts from its own search, and each list keeps to its own.
   */
  it("keeps its search apart from the Players list's", async () => {
    const gameState = createGameState({ scouts: [createScout()] });
    const players = (
      <PlayersListTab gameState={gameState} onSelectPlayer={vi.fn()} onSelectTeam={vi.fn()} />
    );
    const scouting = <ScoutingTab gameState={gameState} onGameUpdate={vi.fn()} />;
    const searchFor = (placeholder: string, text: string) =>
      fireEvent.change(screen.getByPlaceholderText(placeholder), { target: { value: text } });
    const kept = async (query: object) =>
      waitFor(() => expect(lastQuery()).toMatchObject(query), { timeout: 2000 });

    const firstVisit = render(players);
    searchFor("players.searchPlaceholder", "ricci");
    await kept({ search: "ricci", scope: "all", page_size: 30 });
    firstVisit.unmount();

    const scoutingVisit = render(scouting);
    await kept({ search: null, scope: "scoutable", page_size: 20 });
    searchFor("Search players", "smith");
    await kept({ search: "smith", scope: "scoutable", page_size: 20 });
    scoutingVisit.unmount();

    render(players);
    await kept({ search: "ricci", scope: "all", page_size: 30 });
  });

  it("starts a youth scouting search and forwards the updated state", async () => {
    const updatedState = createGameState({
      scouts: [createScout()],
      youthAssignments: [
        {
          id: "ysa-1",
          scout_id: "staff-1",
          region: "Domestic",
          objective: "Balanced",
          target_position: "Defender",
          days_remaining: 5,
        },
      ],
    });
    const onGameUpdate = vi.fn();
    answer("start_youth_scouting", updatedState);

    render(
      <ScoutingTab
        gameState={createGameState({ scouts: [createScout()] })}
        onGameUpdate={onGameUpdate}
      />,
    );

    fireEvent.click(screen.getByRole("combobox", { name: "Youth target" }));
    fireEvent.click(screen.getByRole("option", { name: "Defender" }));

    fireEvent.click(screen.getByRole("button", { name: "Start youth search" }));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("start_youth_scouting", {
        careerToken: 0,
        scoutId: "staff-1",
        region: "Domestic",
        objective: "Balanced",
        targetPosition: "Defender",
      });
      expect(onGameUpdate).toHaveBeenCalledWith(updatedState);
    });
  });

  it("cancels an active youth scouting assignment", async () => {
    const updatedState = createGameState({
      scouts: [createScout()],
      youthAssignments: [
        {
          id: "ysa-1",
          scout_id: "staff-1",
          region: "Domestic",
          objective: "Balanced",
          target_position: "Defender",
          days_remaining: 5,
        },
      ],
    });
    const onGameUpdate = vi.fn();
    answer("cancel_youth_scouting", updatedState);

    render(
      <ScoutingTab
        gameState={createGameState({
          scouts: [createScout()],
          youthAssignments: [
            {
              id: "ysa-1",
              scout_id: "staff-1",
              region: "Domestic",
              objective: "Balanced",
              target_position: "Defender",
              days_remaining: 5,
            },
          ],
        })}
        onGameUpdate={onGameUpdate}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("cancel_youth_scouting", {
        careerToken: 0,
        assignmentId: "ysa-1",
      });
      expect(onGameUpdate).toHaveBeenCalledWith(updatedState);
    });
  });

  it("only offers free scouts when reassigning a youth search", () => {
    render(
      <ScoutingTab
        gameState={createGameState({
          scouts: [createScout(), createScout({ id: "staff-2", first_name: "Alex" })],
          assignments: [
            {
              id: "assignment-1",
              scout_id: "staff-2",
              player_id: "player-1",
              days_remaining: 3,
            },
          ],
          youthAssignments: [
            {
              id: "ysa-1",
              scout_id: "staff-1",
              region: "Domestic",
              objective: "Balanced",
              target_position: "Defender",
              days_remaining: 5,
            },
          ],
        })}
        onGameUpdate={vi.fn()}
      />,
    );

    expect(screen.getByRole("combobox", { name: "Reassign ysa-1" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Reassign" })).toBeDisabled();
  });

  it("opens and submits a transfer bid from the scouting search context menu", async () => {
    const updatedState = createGameState();
    const onGameUpdate = vi.fn();

    invokeMock.mockImplementation(async (command: string) => {
      if (command === "get_players_page") {
        return marketPageOf(marketPlayers);
      }
      if (command === "preview_transfer_bid_financial_impact") {
        return {
          projection: {
            transfer_budget_before: 250000,
            transfer_budget_after: -100000,
            finance_before: 500000,
            finance_after: 150000,
            annual_wage_bill_before: 1000,
            annual_wage_bill_after: 2000,
            annual_wage_budget: 50000,
            projected_wage_budget_usage_pct: 4,
            exceeds_transfer_budget: false,
            exceeds_finance: false,
          },
        };
      }

      if (command === "make_transfer_bid") {
        return {
          decision: "counter_offer",
          suggested_fee: 425000,
          is_terminal: false,
          feedback: {
            mood: "firm",
            headline_key: "headline",
            detail_key: null,
            tension: 45,
            patience: 62,
            round: 1,
          },
          game: updatedState,
        };
      }

      return updatedState;
    });

    const state = createGameState({ scouts: [createScout()] });
    marketPlayers = state.players;

    render(
      <ScoutingTab
        gameState={state}
        onGameUpdate={onGameUpdate}
        onSelectPlayer={vi.fn()}
        onSelectTeam={vi.fn()}
      />,
    );

    const playerRow = (await screen.findByText("John Smith")).closest("tr");
    expect(playerRow).not.toBeNull();

    fireEvent.contextMenu(playerRow as HTMLTableRowElement);
    fireEvent.click(screen.getByRole("menuitem", { name: "Make Transfer Bid" }));

    expect(screen.getByText("Make Transfer Bid")).toBeInTheDocument();

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("preview_transfer_bid_financial_impact", {
        playerId: "player-1",
        fee: 350000,
      });
    });

    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Submit Bid" })).not.toBeDisabled();
    });

    fireEvent.click(screen.getByRole("button", { name: "Submit Bid" }));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("make_transfer_bid", {
        careerToken: 0,
        playerId: "player-1",
        fee: 350000,
      });
      expect(onGameUpdate).toHaveBeenCalledWith(updatedState);
    });
  });
});
