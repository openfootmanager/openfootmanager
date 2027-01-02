import { invoke } from "@tauri-apps/api/core";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

import i18n, { i18nReady } from "../../i18n";
import type { FinalTableData } from "../../services/competitionsService";
import type { GameStateData } from "../../store/gameStore";
import { createSeasonContext } from "../../test-utils/factories";
import { career, finalTable, renewed, viewOf } from "../../test-utils/finalTableFixtures";
import ScheduleTab from "./ScheduleTab";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
const mockedInvoke = vi.mocked(invoke);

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

function answer(game: GameStateData, tables: Record<string, FinalTableData>) {
  mockedInvoke.mockImplementation(async (command, args) => {
    if (command === "get_competitions_view") return viewOf(game, Object.keys(tables));
    if (command === "get_final_table") {
      return tables[(args as { competitionId: string }).competitionId] ?? null;
    }
    return null;
  });
}

describe("Schedule between two seasons", () => {
  /**
   * Given the manager's preseason, with last season's final table kept
   * When Standings is opened
   * Then it shows that table, marked as last season's, in place of the note that it opens later
   */
  it("shows last season's final table in Standings until the new season starts", async () => {
    const game = career([], renewed("own", "Premier League"));
    game.season_context = createSeasonContext({ season_start: "2027-04-15" });
    answer(game, { own: finalTable("own", "Premier League") });
    render(<ScheduleTab gameState={game} onSelectTeam={vi.fn()} />);

    fireEvent.click(screen.getByRole("button", { name: "Standings" }));

    expect(await screen.findByRole("note")).toHaveTextContent("Last season's final table");
    expect(screen.getByRole("heading", { name: /Season 2026/ })).toBeInTheDocument();
    expect(screen.getByRole("cell", { name: "2 Relegation" })).toBeInTheDocument();
    expect(screen.queryByText(/^League standings will unlock/)).toBeNull();
  });

  /**
   * Given a career that follows both leagues, a club promoted to the Premier League between two
   *       seasons, and the backend naming the Second Division it finished in as the competition to
   *       open on, for its final table
   * When Schedule is opened
   * Then it opens on the Premier League, whose calendar has the club's next matches
   */
  it("opens on the league the club plays in next, not the one it finished in", async () => {
    const newLeague = {
      ...renewed("own", "Premier League"),
      participant_ids: ["team-1", "west"],
    };
    const game = career([renewed("old", "Second Division")], newLeague);
    mockedInvoke.mockImplementation(async (command) =>
      command === "get_competitions_view"
        ? {
            ...viewOf(game, ["old"]),
            followed_competition_ids: ["own", "old"],
            user_competition_id: "old",
          }
        : null,
    );

    render(<ScheduleTab gameState={game} onSelectTeam={vi.fn()} />);
    await act(async () => {});

    expect(mockedInvoke).toHaveBeenCalledWith("get_competitions_view", expect.anything());
    expect(screen.getByRole("combobox", { name: "Competition" })).toHaveTextContent(
      "Premier League",
    );
  });

  /**
   * Given a league abroad the career does not follow, open in Standings on its last day
   * When the day passes and the league is renewed
   * Then the league stays chosen, and its final table takes the place of the live one
   */
  it("keeps a league it does not follow open when it is renewed", async () => {
    const { competition: ended } = finalTable("abroad", "Coastal League");
    const lastDay = career([ended]);
    answer(lastDay, {});
    const page = render(<ScheduleTab gameState={lastDay} onSelectTeam={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: "Standings" }));
    fireEvent.click(await screen.findByRole("combobox", { name: "Competition" }));
    fireEvent.click(screen.getByRole("option", { name: "Coastal League" }));

    const renewal = career([renewed("abroad", "Coastal League")]);
    const nextDay = {
      ...renewal,
      clock: { ...renewal.clock, current_date: "2026-12-05T00:00:00Z" },
    };
    answer(nextDay, { abroad: finalTable("abroad", "Coastal League") });
    page.rerender(<ScheduleTab gameState={nextDay} onSelectTeam={vi.fn()} />);

    expect(await screen.findByRole("note")).toHaveTextContent("Last season's final table");
    expect(screen.getByRole("combobox", { name: "Competition" })).toHaveTextContent(
      "Coastal League",
    );
  });
});
