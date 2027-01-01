import { invoke } from "@tauri-apps/api/core";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

import i18n, { i18nReady } from "../../i18n";
import type { FinalTableData } from "../../services/competitionsService";
import type { GameStateData } from "../../store/gameStore";
import { createSeasonContext } from "../../test-utils/factories";
import {
  career,
  finalTable,
  match,
  renewed,
  row,
  viewOf,
} from "../../test-utils/finalTableFixtures";
import { matchReport } from "../../test-utils/matchReport";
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

type Answers = Record<string, (args: Record<string, unknown>) => unknown>;

/** The backend for `game`, whose leagues named in `tables` show a final table. */
function answer(game: GameStateData, tables: Record<string, FinalTableData>, more: Answers = {}) {
  const answers: Answers = {
    get_competitions_view: () => viewOf(game, Object.keys(tables)),
    get_final_table: ({ competitionId }) => tables[competitionId as string] ?? null,
    get_match_report: () => matchReport("retired"),
    ...more,
  };
  mockedInvoke.mockImplementation(
    async (command, args) => answers[command]?.(args as Record<string, unknown>) ?? null,
  );
}

function openTournaments(game: GameStateData, tables: Record<string, FinalTableData>) {
  answer(game, tables);
  return render(<TournamentsTab gameState={game} onSelectTeam={vi.fn()} />);
}

const neverAnswers = () => new Promise(() => {});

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

  /**
   * Given a league abroad on its final table, with a match report open from its results
   * When a day passes and the new answer is still on its way
   * Then the table's season and the report stay, and closing it returns to the score
   */
  it("keeps the final table and an open report when a day passes", async () => {
    const tables = { abroad: finalTable("abroad", "Coastal League") };
    const game = career([renewed("abroad", "Coastal League")]);
    const page = openTournaments(game, tables);
    await choose("Coastal League");
    fireEvent.click(screen.getByRole("button", { name: "Fixtures" }));
    const score = await screen.findByRole("button", { name: /East Borough 0 - 1 West Town/ });
    fireEvent.click(score);
    await screen.findByRole("dialog", { name: "Match Details" });

    const nextDay = { ...game, clock: { ...game.clock, current_date: "2026-12-06T00:00:00Z" } };
    answer(nextDay, tables, { get_final_table: neverAnswers });
    const asked = () =>
      mockedInvoke.mock.calls.filter(([command]) => command === "get_final_table").length;
    const before = asked();
    page.rerender(<TournamentsTab gameState={nextDay} onSelectTeam={vi.fn()} />);
    await waitFor(() => expect(asked()).toBeGreaterThan(before));

    const report = screen.getByRole("dialog", { name: "Match Details" });
    expect(screen.getByText(MARK)).toBeInTheDocument();
    fireEvent.keyDown(report, { key: "Escape" });
    expect(score).toHaveFocus();
  });

  /**
   * Given a league abroad that has a final table
   * When the table is on its way, then fails, and is asked for again
   * Then the page says it is loading, then that it couldn't load, and never shows the table of zeros
   */
  it("shows no table of zeros while the final table loads or after it fails", async () => {
    const tables = { abroad: finalTable("abroad", "Coastal League") };
    const game = career([renewed("abroad", "Coastal League")]);
    let fail: (reason: string) => void = () => {
      throw new Error("The final table was never asked for");
    };
    answer(game, tables, {
      get_final_table: ({ competitionId }) =>
        competitionId === "abroad" ? new Promise((_, reject) => (fail = reject)) : null,
    });
    render(<TournamentsTab gameState={game} onSelectTeam={vi.fn()} />);
    await choose("Coastal League");
    fireEvent.click(screen.getByRole("button", { name: "Standings" }));

    expect(await screen.findByRole("status")).toHaveTextContent("Loading...");
    expect(screen.queryByRole("table")).toBeNull();

    const silenced = vi.spyOn(console, "error").mockImplementation(() => {});
    fail("no answer");
    expect(await screen.findByRole("alert")).toHaveTextContent("Couldn't load");
    expect(screen.queryByRole("table")).toBeNull();
    silenced.mockRestore();

    answer(game, tables);
    fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByText(MARK)).toBeInTheDocument();
    expect(clubsInOrder()).toEqual(["West Town", "East Borough"]);
  });

  /**
   * Given the manager's finished league open in Tournaments
   * When an agent ends the season, which renews the league on the same day
   * Then the page shows the final table, marked as last season's
   */
  it("picks up a season ended on the same day", async () => {
    const { competition: ended } = finalTable("own", "Premier League");
    const game = career([], ended);
    const page = openTournaments(game, {});
    await waitFor(() =>
      expect(mockedInvoke).toHaveBeenCalledWith("get_final_table", { competitionId: "own" }),
    );
    expect(screen.queryByText(MARK)).toBeNull();

    const sameDay = career([], renewed("own", "Premier League"));
    answer(sameDay, { own: finalTable("own", "Premier League") });
    page.rerender(<TournamentsTab gameState={sameDay} onSelectTeam={vi.fn()} />);

    expect(await screen.findByText(MARK)).toBeInTheDocument();
  });

  /**
   * Given a league abroad on its final table
   * When Awards is opened
   * Then the header is the new season's, as the awards are, with no mark
   */
  it("heads the awards with the season they are of", async () => {
    openTournaments(career([renewed("abroad", "Coastal League")]), {
      abroad: finalTable("abroad", "Coastal League"),
    });
    await choose("Coastal League");
    expect(await screen.findByText(/^Season 2026/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Awards" }));

    expect(screen.getByText(/^Season 2027/)).toBeInTheDocument();
    expect(screen.queryByRole("note")).toBeNull();
  });
});
