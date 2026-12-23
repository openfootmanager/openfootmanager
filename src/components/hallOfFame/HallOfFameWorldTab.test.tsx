import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { fetchHallOfFameChampions, fetchHallOfFameLegends } from "../../services/retireesService";
import type { GameStateData, TeamData } from "../../store/gameStore";
import { useSettingsStore } from "../../store/settingsStore";
import type { HallOfFameLegendData, PastChampionData } from "../../store/types";
import HallOfFameWorldTab from "./HallOfFameWorldTab";
import { createSeasonContext } from "../../test-utils/factories";

vi.mock("../../services/retireesService", () => ({
  fetchHallOfFameLegends: vi.fn(),
  fetchHallOfFameChampions: vi.fn(),
}));

const mockedFetchLegends = vi.mocked(fetchHallOfFameLegends);
const mockedFetchChampions = vi.mocked(fetchHallOfFameChampions);

vi.mock("../../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../../test-utils/positionTable");
  return cannedPositionsModule();
});

function showAs(view: "cards" | "table") {
  useSettingsStore.setState({
    settings: { ...useSettingsStore.getState().settings, list_view: view },
  });
}

/** The game's language, which a test may change. */
const game = vi.hoisted(() => ({ language: "en" }));

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, params?: Record<string, string | number>) => {
      if (key === "hallOfFameWorld.title") return "Hall of Fame";
      if (key === "hallOfFameWorld.subtitle") return "Retired legends and past champions";
      if (key === "hallOfFameWorld.legends") return "Retired Legends";
      if (key === "hallOfFameWorld.pastChampions") return "Past Champions";
      if (key === "hallOfFameWorld.noLegends") return "No retired legends recorded yet.";
      if (key === "hallOfFameWorld.noChampions") return "No past champions recorded yet.";
      if (key === "hallOfFameWorld.appearances") return "Appearances";
      if (key === "hallOfFameWorld.goals") return "Goals";
      if (key === "hallOfFameWorld.assists") return "Assists";
      if (key === "hallOfFameWorld.titles") return "Titles";
      if (key === "hallOfFameWorld.lastClub") return "Last club";
      if (key === "hallOfFameWorld.finalSeason") return "Final season";
      if (key === "hallOfFameWorld.played") return "Played";
      if (key === "hallOfFameWorld.record") return "Record";
      if (key === "hallOfFameWorld.goalDifference") return "Goal difference";
      if (key === "hallOfFameWorld.legendsCount") return `${params?.count} legends`;
      if (key === "hallOfFameWorld.championsCount") return `${params?.count} title-winning seasons`;
      if (key === "hallOfFameWorld.seasonLabel") return `Season ${params?.season}`;
      if (key === "hallOfFameWorld.worldCupChampions") return "World Cup Champions";
      if (key === "hallOfFameWorld.worldCupEdition") return `${params?.year} World Cup`;
      if (key === "players.showingRange")
        return `${params?.from}-${params?.to} of ${params?.total}`;
      return key;
    },
    i18n: { language: game.language },
  }),
}));

function createTeam(overrides: Partial<TeamData> = {}): TeamData {
  return {
    id: "team-1",
    name: "Alpha FC",
    short_name: "ALP",
    country: "ENG",
    city: "London",
    stadium_name: "Alpha Ground",
    stadium_capacity: 30000,
    finance: 1000000,
    manager_id: "manager-1",
    reputation: 650,
    wage_budget: 500000,
    transfer_budget: 750000,
    season_income: 0,
    season_expenses: 0,
    formation: "4-3-3",
    play_style: "Balanced",
    training_focus: "General",
    training_intensity: "Balanced",
    training_schedule: "Balanced",
    founded_year: 1900,
    colors: { primary: "#000000", secondary: "#ffffff" },
    starting_xi_ids: [],
    form: [],
    history: [],
    ...overrides,
  };
}

function createLegend(overrides: Partial<HallOfFameLegendData> = {}): HallOfFameLegendData {
  return {
    player_id: "player-1",
    full_name: "Victor Vale",
    nationality: "ENG",
    football_nation: "ENG",
    position: "Forward",
    appearances: 305,
    goals: 138,
    assists: 47,
    titles: 2,
    last_club_name: "Beta United",
    final_season: 2,
    ...overrides,
  };
}

function createTitle(overrides: Partial<PastChampionData> & { team_id: string }): PastChampionData {
  return {
    season: 1,
    record: {
      season: 1,
      league_position: 1,
      played: 38,
      won: 25,
      drawn: 8,
      lost: 5,
      goals_for: 72,
      goals_against: 30,
      competition_id: "div-1",
    },
    ...overrides,
  };
}

function createGameState(): GameStateData {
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
      nationality: "ENG",
      football_nation: "ENG",
      reputation: 72,
      satisfaction: 63,
      fan_approval: 61,
      team_id: "team-1",
      career_stats: {
        matches_managed: 120,
        wins: 64,
        draws: 22,
        losses: 34,
        trophies: 2,
        best_finish: 1,
      },
      career_history: [],
    },
    teams: [
      createTeam({
        history: [
          {
            season: 1,
            league_position: 1,
            played: 38,
            won: 25,
            drawn: 8,
            lost: 5,
            goals_for: 72,
            goals_against: 30,
            competition_id: "div-1",
          },
        ],
      }),
      createTeam({
        id: "team-2",
        name: "Beta United",
        short_name: "BET",
        country: "ESP",
        history: [
          {
            season: 2,
            league_position: 1,
            played: 38,
            won: 24,
            drawn: 9,
            lost: 5,
            goals_for: 69,
            goals_against: 28,
            competition_id: "div-1",
          },
        ],
      }),
    ],
    players: [],
    staff: [],
    messages: [],
    news: [],
    league: null,
    scouting_assignments: [],
    board_objectives: [],
  };
}

describe("HallOfFameWorldTab", () => {
  beforeEach(() => {
    showAs("cards");
    game.language = "en";
    mockedFetchLegends.mockReset();
    mockedFetchLegends.mockResolvedValue([]);
    mockedFetchChampions.mockReset();
    mockedFetchChampions.mockResolvedValue([
      createTitle({ team_id: "team-1", season: 1 }),
      createTitle({ team_id: "team-2", season: 2 }),
    ]);
  });

  /**
   * Given a world whose players list holds no retirees (they live in the archive)
   * When the Hall of Fame renders
   * Then the legends and the champions are the ones the backend names
   */
  it("renders the backend's retired legends and past champions", async () => {
    mockedFetchLegends.mockResolvedValue([
      createLegend(),
      createLegend({ player_id: "player-2", full_name: "Nico North", titles: 1 }),
    ]);

    render(<HallOfFameWorldTab gameState={createGameState()} />);

    expect(await screen.findByText("Victor Vale")).toBeInTheDocument();
    expect(screen.getByText("Hall of Fame")).toBeInTheDocument();
    expect(screen.getByText("Nico North")).toBeInTheDocument();
    expect(screen.getByText("Titles: 2")).toBeInTheDocument();
    expect(mockedFetchLegends).toHaveBeenCalledTimes(1);
    expect(screen.getByText("Alpha FC")).toBeInTheDocument();
    expect(screen.getByText("Beta United")).toBeInTheDocument();
  });

  /**
   * Given a club whose history holds a first place that the backend does not name a title
   *       (it was won in a second division)
   * When the Hall of Fame renders
   * Then only the titles the backend names are listed, and the count follows it.
   */
  it("lists the titles the backend names, not every first place in a club's history", async () => {
    mockedFetchChampions.mockResolvedValue([createTitle({ team_id: "team-2", season: 2 })]);

    render(<HallOfFameWorldTab gameState={createGameState()} />);

    expect(await screen.findByText("Beta United")).toBeInTheDocument();
    expect(screen.queryByText("Alpha FC")).not.toBeInTheDocument();
    expect(screen.getByText("1 title-winning seasons")).toBeInTheDocument();
  });

  /**
   * Given the Hall of Fame is open on one career
   * When another career is installed under the same game date (an MCP career switch)
   * Then the legends and the champions are asked for again, so the old career's do not stay on screen.
   */
  it("asks the backend again when the career changes under an unchanged date", async () => {
    const first = { ...createGameState(), career_token: 1 };
    const { rerender } = render(<HallOfFameWorldTab gameState={first} />);
    await screen.findByText("Beta United");
    expect(mockedFetchChampions).toHaveBeenCalledTimes(1);
    expect(mockedFetchLegends).toHaveBeenCalledTimes(1);

    rerender(<HallOfFameWorldTab gameState={{ ...first, career_token: 2 }} />);

    await waitFor(() => expect(mockedFetchChampions).toHaveBeenCalledTimes(2));
    expect(mockedFetchLegends).toHaveBeenCalledTimes(2);
  });

  it("says so when the world has no legends yet", async () => {
    render(<HallOfFameWorldTab gameState={createGameState()} />);

    expect(await screen.findByText("No retired legends recorded yet.")).toBeInTheDocument();
  });

  it("shows World Cup champions when the world has crowned one", () => {
    const state = createGameState();
    state.world_history = {
      world_cup_champions: [
        { year: 2026, nation_code: "BR", nation_name: "Brazil" },
        { year: 2022, nation_code: "AR", nation_name: "Argentina" },
      ],
    };

    render(<HallOfFameWorldTab gameState={state} />);

    expect(screen.getByText("World Cup Champions")).toBeInTheDocument();
    expect(screen.getByTestId("world-cup-champion-2026")).toHaveTextContent("Brazil");
    expect(screen.getByTestId("world-cup-champion-2022")).toHaveTextContent("Argentina");
    expect(screen.getByText("2026 World Cup")).toBeInTheDocument();
  });

  it("hides the World Cup section before any cup is won", () => {
    render(<HallOfFameWorldTab gameState={createGameState()} />);
    expect(screen.queryByText("World Cup Champions")).not.toBeInTheDocument();
  });

  it("routes player and team selection from the hall of fame cards", async () => {
    mockedFetchLegends.mockResolvedValue([createLegend()]);
    const onSelectPlayer = vi.fn();
    const onSelectTeam = vi.fn();

    render(
      <HallOfFameWorldTab
        gameState={createGameState()}
        onSelectPlayer={onSelectPlayer}
        onSelectTeam={onSelectTeam}
      />,
    );

    fireEvent.click(await screen.findByRole("button", { name: "Victor Vale" }));
    fireEvent.click(screen.getByRole("button", { name: "Beta United" }));

    expect(onSelectPlayer).toHaveBeenCalledWith("player-1");
    expect(onSelectTeam).toHaveBeenCalledWith("team-2");
  });

  /**
   * Given a legend whose backend position is granular
   * When the hall of fame lists them
   * Then the position is the translated granular label, not the raw string.
   */
  it("shows a legend's granular natural position as a translated label", async () => {
    mockedFetchLegends.mockResolvedValue([createLegend({ position: "LeftBack" })]);

    render(<HallOfFameWorldTab gameState={createGameState()} />);

    expect(await screen.findByText("common.positions.LeftBack")).toBeInTheDocument();
    expect(screen.queryByText("LeftBack")).not.toBeInTheDocument();
  });

  describe("legends list", () => {
    const vale = createLegend({ goals: 10, position: "Striker" });
    const north = createLegend({
      player_id: "player-2",
      full_name: "Nico North",
      goals: 200,
      position: "LeftBack",
    });
    // The backend ranks them in this order, which is no figure's order in either direction.
    const west = createLegend({
      player_id: "player-3",
      full_name: "Walt West",
      goals: 5,
      position: "Striker",
    });
    const ranking = ["Victor Vale", "Nico North", "Walt West"];
    const named = () =>
      screen
        .getAllByRole("button", { name: /^(Victor Vale|Nico North|Walt West)$/ })
        .map((button) => button.textContent);

    beforeEach(() => {
      showAs("table");
      mockedFetchLegends.mockResolvedValue([vale, north, west]);
    });

    const open = async (onSelectPlayer = vi.fn()) => {
      render(<HallOfFameWorldTab gameState={createGameState()} onSelectPlayer={onSelectPlayer} />);
      await screen.findByRole("table", { name: "Retired Legends" });
    };

    /**
     * Given table as the saved list view
     * When the Hall of Fame opens
     * Then the legends are rows in the backend's order, and a name opens the player.
     */
    it("lists the legends as a table in the backend's order", async () => {
      const onSelectPlayer = vi.fn();
      await open(onSelectPlayer);

      expect(named()).toEqual(ranking);
      fireEvent.click(screen.getByRole("button", { name: "Nico North" }));
      expect(onSelectPlayer).toHaveBeenCalledWith("player-2");
    });

    /**
     * Given the table
     * When the goals header is pressed, and pressed again
     * Then the top scorer comes first, then last.
     */
    it("sorts by a figure's header, best first and then reversed", async () => {
      await open();

      fireEvent.click(screen.getByRole("button", { name: "Goals" }));
      expect(named()).toEqual(["Nico North", "Victor Vale", "Walt West"]);

      fireEvent.click(screen.getByRole("button", { name: "Goals" }));
      expect(named()).toEqual(["Walt West", "Victor Vale", "Nico North"]);
    });

    /**
     * Given the table sorted by goals
     * When the ranking's header is pressed
     * Then the backend's order is back.
     */
    it("returns to the backend's ranking from the # header", async () => {
      await open();
      fireEvent.click(screen.getByRole("button", { name: "Goals" }));
      expect(named()).toEqual(["Nico North", "Victor Vale", "Walt West"]);

      fireEvent.click(screen.getByRole("button", { name: "hallOfFameWorld.ranking" }));

      expect(named()).toEqual(ranking);
    });

    /**
     * Given cards as the saved list view
     * When a field is picked in the sort control, and then the ranking
     * Then the cards follow it, and go back to the backend's order.
     */
    it("sorts the cards and returns them to the ranking", async () => {
      showAs("cards");
      render(<HallOfFameWorldTab gameState={createGameState()} />);
      await screen.findByRole("button", { name: "Victor Vale" });
      const sortBy = (option: string) => {
        fireEvent.click(screen.getByRole("combobox", { name: "common.sortBy" }));
        fireEvent.click(screen.getByRole("option", { name: option }));
      };

      sortBy("Goals");
      expect(named()).toEqual(["Nico North", "Victor Vale", "Walt West"]);

      sortBy("hallOfFameWorld.ranking");
      expect(named()).toEqual(ranking);
    });

    /**
     * Given three legends
     * When a search narrows them to one
     * Then the status region says how many are left.
     */
    it("announces how many legends the filters leave", async () => {
      await open();

      fireEvent.change(screen.getByRole("textbox", { name: "players.searchPlaceholder" }), {
        target: { value: "nico" },
      });

      expect(screen.getByRole("status")).toHaveTextContent("1-1 of 1");
    });

    /**
     * Given three legends
     * When a name is searched for
     * Then only the matching legend stays.
     */
    it("searches the legends by name", async () => {
      await open();

      fireEvent.change(screen.getByRole("textbox", { name: "players.searchPlaceholder" }), {
        target: { value: "nico" },
      });

      expect(named()).toEqual(["Nico North"]);
    });

    /**
     * Given two strikers and a left back
     * When the defenders are picked
     * Then only the left back stays: the group is the backend's.
     */
    it("narrows the legends to a position group", async () => {
      await open();

      fireEvent.click(screen.getByRole("combobox", { name: "common.position" }));
      fireEvent.click(screen.getByRole("option", { name: "common.positionGroups.Defender" }));

      expect(named()).toEqual(["Nico North"]);
    });

    /**
     * Given three legends
     * When the search matches none of them
     * Then the list says so.
     */
    it("says so when no legend passes the filters", async () => {
      await open();

      fireEvent.change(screen.getByRole("textbox", { name: "players.searchPlaceholder" }), {
        target: { value: "nobody" },
      });

      expect(screen.getByText("players.noMatch")).toHaveAttribute("role", "status");
      expect(screen.queryByRole("table")).not.toBeInTheDocument();
    });

    /**
     * Given more legends than one page holds
     * When the next page is asked for
     * Then the rest are shown.
     */
    it("pages a long list", async () => {
      mockedFetchLegends.mockResolvedValue(
        Array.from({ length: 21 }, (_, index) =>
          createLegend({ player_id: `p${index}`, full_name: `Legend ${index}` }),
        ),
      );
      await open();
      expect(screen.queryByRole("button", { name: "Legend 20" })).not.toBeInTheDocument();

      fireEvent.click(screen.getByRole("button", { name: "common.nextPage" }));

      expect(screen.getByRole("button", { name: "Legend 20" })).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Legend 0" })).not.toBeInTheDocument();
    });

    /**
     * Given a legend whose footballing nation is not his nationality
     * When that nation is searched for
     * Then he alone stays: the search reads the footballing nation, by its name.
     */
    it("searches the legends by their footballing nation", async () => {
      mockedFetchLegends.mockResolvedValue([
        vale,
        createLegend({
          player_id: "player-2",
          full_name: "Nico North",
          nationality: "ENG",
          football_nation: "BRA",
        }),
      ]);
      await open();

      fireEvent.change(screen.getByRole("textbox", { name: "players.searchPlaceholder" }), {
        target: { value: "brazil" },
      });

      expect(screen.getByRole("button", { name: "Nico North" })).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Victor Vale" })).not.toBeInTheDocument();
    });

    /**
     * Given a game in Turkish, where a capital I lowercases to a dotless one
     * When Igor and İlkay are searched for with the plain letters
     * Then each is found, as the Players list would find them.
     */
    it("finds a name typed with plain letters, whatever the game's language", async () => {
      game.language = "tr";
      mockedFetchLegends.mockResolvedValue([
        createLegend({ full_name: "Igor Petrov" }),
        createLegend({ player_id: "player-2", full_name: "İlkay Aydın" }),
      ]);
      await open();
      const search = screen.getByRole("textbox", { name: "players.searchPlaceholder" });

      fireEvent.change(search, { target: { value: "igor" } });
      expect(screen.getByRole("button", { name: "Igor Petrov" })).toBeInTheDocument();

      fireEvent.change(search, { target: { value: "ilkay aydin" } });
      expect(screen.getByRole("button", { name: "İlkay Aydın" })).toBeInTheDocument();
    });
  });

  describe("a legends list of several pages", () => {
    /** 45 legends: "Legend 0" ranks first, and the last of them has scored the most. */
    const many = Array.from({ length: 45 }, (_, index) =>
      createLegend({
        player_id: `p${index}`,
        full_name: `Legend ${index}`,
        goals: index,
        position: "Striker",
      }),
    );

    beforeEach(() => {
      showAs("table");
      mockedFetchLegends.mockResolvedValue(many);
    });

    // A name is a button only where it opens the player.
    const tab = (gameState = createGameState()) => (
      <HallOfFameWorldTab gameState={gameState} onSelectPlayer={vi.fn()} />
    );
    const shown = (name: string) => screen.queryByRole("button", { name });
    const nextPage = () => fireEvent.click(screen.getByRole("button", { name: "common.nextPage" }));
    const openOnPageTwo = async () => {
      render(tab());
      await screen.findByRole("button", { name: "Legend 0" });
      nextPage();
      expect(shown("Legend 0")).not.toBeInTheDocument();
    };

    /**
     * Given the second page
     * When the goals header is pressed
     * Then the list starts again from the top scorer.
     */
    it("goes back to the first page on a sort", async () => {
      await openOnPageTwo();

      fireEvent.click(screen.getByRole("button", { name: "Goals" }));

      expect(shown("Legend 44")).toBeInTheDocument();
    });

    /**
     * Given the second page
     * When a search is typed that still leaves several pages
     * Then the list shows the first of them.
     */
    it("goes back to the first page on a search", async () => {
      await openOnPageTwo();

      fireEvent.change(screen.getByRole("textbox", { name: "players.searchPlaceholder" }), {
        target: { value: "legend" },
      });

      expect(shown("Legend 0")).toBeInTheDocument();
    });

    /**
     * Given the second page
     * When a position group is picked that still leaves several pages
     * Then the list shows the first of them.
     */
    it("goes back to the first page on a position filter", async () => {
      await openOnPageTwo();

      fireEvent.click(screen.getByRole("combobox", { name: "common.position" }));
      fireEvent.click(screen.getByRole("option", { name: "common.positionGroups.Forward" }));

      expect(shown("Legend 0")).toBeInTheDocument();
    });

    /**
     * Given the last of three pages
     * When the game moves on and the archive asked for again is one page long
     * Then that page is shown, not an empty third one.
     */
    it("holds at the last page when the list gets shorter", async () => {
      const view = render(tab());
      await screen.findByRole("button", { name: "Legend 0" });
      nextPage();
      nextPage();
      expect(shown("Legend 44")).toBeInTheDocument();

      mockedFetchLegends.mockResolvedValue(many.slice(0, 10));
      const later = createGameState();
      later.clock.current_date = "2026-08-11T00:00:00Z";
      view.rerender(tab(later));

      expect(await screen.findByRole("button", { name: "Legend 9" })).toBeInTheDocument();
      expect(shown("Legend 0")).toBeInTheDocument();
    });
  });
});
