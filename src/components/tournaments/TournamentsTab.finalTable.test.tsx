import { invoke } from "@tauri-apps/api/core";
import { fireEvent, render, screen, within } from "@testing-library/react";
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

import i18n, { i18nReady } from "../../i18n";
import type { FinalTableData } from "../../services/competitionsService";
import type { FixtureData, GameStateData, LeagueData } from "../../store/gameStore";
import { createSeasonContext, createTeam } from "../../test-utils/factories";
import { matchReport, retiredName } from "../../test-utils/matchReport";
import { createGameState } from "../transfers/TransfersTab.testFixtures";
import TournamentsTab from "./TournamentsTab";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
const mockedInvoke = vi.mocked(invoke);

const MARK = "Last season's final table";
const NEW_SEASON = /New season starts on Thu,? 15 Apr/;

let languageBefore: string;
beforeAll(async () => {
  await i18nReady;
  languageBefore = i18n.language;
  await i18n.changeLanguage("en");
});
afterAll(async () => {
  await i18n.changeLanguage(languageBefore);
});
beforeEach(() => {
  mockedInvoke.mockReset();
});

function row(team_id: string, won: number) {
  const lost = 2 - won;
  return {
    team_id,
    played: 2,
    won,
    drawn: 0,
    lost,
    goals_for: won,
    goals_against: lost,
    points: won * 3,
  };
}

function match(over: Partial<FixtureData>): FixtureData {
  return {
    competitive: true,
    advancing_team_id: null,
    id: "new-opener",
    matchday: 1,
    date: "2027-04-15",
    home_team_id: "east",
    away_team_id: "west",
    competition: "League",
    status: "Scheduled",
    result: null,
    ...over,
  };
}

/** A league of East Borough and West Town drawn up for its 2027 season, with nothing played. */
function renewed(id: string, name: string): LeagueData {
  return {
    id,
    name,
    season: 2027,
    kind: "League",
    participant_ids: ["east", "west"],
    fixtures: [match({})],
    standings: [
      { ...row("east", 0), played: 0, lost: 0, goals_against: 0 },
      { ...row("west", 0), played: 0, lost: 0, goals_against: 0 },
    ],
  };
}

/** Its 2026 season: West Town won both matches and East Borough went down. */
function finalTable(id: string, name: string): FinalTableData {
  return {
    competition: {
      ...renewed(id, name),
      season: 2026,
      standings: [row("west", 2), row("east", 0)],
      fixtures: [
        match({
          id: "last-match",
          matchday: 2,
          date: "2026-12-04",
          status: "Completed",
          result: {
            home_goals: 0,
            away_goals: 1,
            home_scorers: [],
            away_scorers: [{ player_id: "retired", minute: 14 }],
          },
        }),
      ],
    },
    zones: { promotion: [], relegation: [2] },
    new_season_starts_on: "2027-04-15",
    player_names: { retired: retiredName("Ana Gol") },
  };
}

const ownLeague: LeagueData = {
  id: "own",
  name: "Premier League",
  season: 2026,
  kind: "League",
  participant_ids: ["team-1", "team-2"],
  fixtures: [],
  standings: [row("team-1", 1), row("team-2", 1)],
};

/** The career follows `ownLeague` alone; `others` are the rest of the world's leagues. */
function career(others: LeagueData[], own = ownLeague): GameStateData {
  const game = createGameState();
  game.career_token = 7;
  game.manager.team_id = "team-1";
  game.teams = [
    createTeam({ id: "team-1", name: "Alpha FC" }),
    createTeam({ id: "team-2", name: "Beta FC" }),
    createTeam({ id: "east", name: "East Borough" }),
    createTeam({ id: "west", name: "West Town" }),
  ];
  game.season_context = createSeasonContext({ phase: "InSeason" });
  game.league = own;
  game.competitions = [own, ...others];
  game.active_competition_ids = [own.id];
  return game;
}

/** Opens Tournaments on `game`, where the backend gives the leagues of `tables` a final table. */
function openTournaments(game: GameStateData, tables: Record<string, FinalTableData>) {
  mockedInvoke.mockImplementation(async (command, args) => {
    if (command === "get_competitions_view") {
      return {
        competitions: game.competitions,
        team_names: Object.fromEntries(game.teams.map((team) => [team.id, team.name])),
        player_names: {},
        manager_team_id: "team-1",
        user_competition_id: "own",
        active_competition_ids: ["own"],
        final_table_competition_ids: Object.keys(tables),
      };
    }
    if (command === "get_final_table") {
      return tables[(args as { competitionId: string }).competitionId] ?? null;
    }
    if (command === "get_match_report") return matchReport("retired");
    return null;
  });
  render(<TournamentsTab gameState={game} onSelectTeam={vi.fn()} />);
}

async function choose(league: string) {
  fireEvent.click(await screen.findByRole("combobox", { name: "Competition" }));
  fireEvent.click(screen.getByRole("option", { name: league }));
}

const clubsInOrder = () =>
  within(screen.getByRole("table"))
    .getAllByRole("button")
    .map((club) => club.textContent);

describe("a league between its last match and its new season", () => {
  /**
   * Given a league abroad the career does not follow, renewed the evening it ended
   * When it is opened in Tournaments
   * Then it shows last season's final table and who went down, marked as last season's, with the
   *      date the new season starts
   */
  it("shows the final table of a league abroad and when the new season starts", async () => {
    openTournaments(career([renewed("abroad", "Coastal League")]), {
      abroad: finalTable("abroad", "Coastal League"),
    });

    await choose("Coastal League");
    fireEvent.click(screen.getByRole("button", { name: "Standings" }));

    const note = await screen.findByRole("note");
    expect(note).toHaveTextContent(MARK);
    expect(note).toHaveTextContent(NEW_SEASON);
    expect(
      screen.getByRole("heading", { name: "Coastal League — Season 2026" }),
    ).toBeInTheDocument();
    expect(clubsInOrder()).toEqual(["West Town", "East Borough"]);
    expect(screen.getByRole("cell", { name: "2 Relegation" })).toBeInTheDocument();
  });

  /**
   * Given a league abroad whose new season has its first result
   * When it is opened in Tournaments
   * Then it shows the new season's table, with no mark
   */
  it("shows the new season's table once it has a result", async () => {
    const underWay = renewed("abroad", "Coastal League");
    underWay.standings = [row("east", 2), row("west", 0)];
    underWay.fixtures = [
      match({
        status: "Completed",
        result: { home_goals: 1, away_goals: 0, home_scorers: [], away_scorers: [] },
      }),
    ];
    openTournaments(career([underWay]), {});

    await choose("Coastal League");
    fireEvent.click(screen.getByRole("button", { name: "Standings" }));

    expect(
      await screen.findByRole("heading", { name: "Coastal League — Season 2027" }),
    ).toBeInTheDocument();
    expect(clubsInOrder()).toEqual(["East Borough", "West Town"]);
    expect(screen.queryByRole("note")).toBeNull();
  });

  /**
   * Given a league abroad on its final table, whose scorer has retired since
   * When its overview and then its fixtures are open, and a score is chosen
   * Then the scorers and the results are last season's, and the report is read
   */
  it("shows the finished season's scorers and results beside its final table", async () => {
    openTournaments(career([renewed("abroad", "Coastal League")]), {
      abroad: finalTable("abroad", "Coastal League"),
    });
    await choose("Coastal League");

    expect(await screen.findByText("Ana Gol")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Fixtures" }));
    fireEvent.click(screen.getByRole("button", { name: /East Borough 0 - 1 West Town/ }));

    expect(await screen.findByRole("dialog", { name: "Match Details" })).toBeInTheDocument();
    expect(mockedInvoke).toHaveBeenCalledWith("get_match_report", {
      careerToken: 7,
      competitionId: "abroad",
      fixtureId: "last-match",
    });
  });

  /**
   * Given a country with two halves a year, whose closing half ended last
   * When the opening half is chosen
   * Then the heading and the table are the closing half's, and the picker keeps the choice
   */
  it("shows the half that ended last, whichever half is chosen", async () => {
    const closing = finalTable("closing", "Closing tournament");
    openTournaments(
      career([renewed("opening", "Opening tournament"), renewed("closing", "Closing tournament")]),
      { opening: closing, closing },
    );

    await choose("Opening tournament");

    expect(await screen.findByRole("heading", { name: "Closing tournament" })).toBeInTheDocument();
    expect(screen.getByRole("note")).toHaveTextContent(MARK);
    expect(screen.getByRole("combobox", { name: "Competition" })).toHaveTextContent(
      "Opening tournament",
    );
  });

  /**
   * Given the manager's own preseason, with last season's final table kept
   * When Tournaments opens on the manager's league
   * Then the final table is there, and nothing says that tables are still to come
   */
  it("shows the manager's own final table through preseason", async () => {
    const game = career([], renewed("own", "Premier League"));
    game.season_context = createSeasonContext({ season_start: "2027-04-15" });
    openTournaments(game, { own: finalTable("own", "Premier League") });

    expect(await screen.findByRole("note")).toHaveTextContent(NEW_SEASON);
    expect(clubsInOrder()).toEqual(["West Town", "East Borough"]);
    expect(screen.queryByText(/will appear once the season gets underway/)).toBeNull();
  });

  /**
   * Given the manager's own preseason in a career that kept no record of last season
   * When Tournaments opens on the manager's league
   * Then it says that the table opens with the season, as before
   */
  it("says the table is still to come when last season was not kept", async () => {
    const game = career([], renewed("own", "Premier League"));
    game.season_context = createSeasonContext({ season_start: "2027-04-15" });
    openTournaments(game, {});

    expect(await screen.findByText(/^League standings will unlock/)).toBeInTheDocument();
    expect(screen.queryByRole("table")).toBeNull();
    expect(screen.queryByRole("note")).toBeNull();
  });
});
