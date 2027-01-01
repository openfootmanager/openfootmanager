import { invoke } from "@tauri-apps/api/core";
import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { FinalTableData } from "../services/competitionsService";
import type { GameStateData, LeagueData } from "../store/gameStore";
import { career, finalTable, match, renewed, viewOf } from "../test-utils/finalTableFixtures";
import { useCompetitionChoices } from "./useCompetitionChoices";
import { useFinalTable } from "./useFinalTable";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
const mockedInvoke = vi.mocked(invoke);

beforeEach(() => {
  mockedInvoke.mockReset();
});

const waiting = renewed("abroad", "Coastal League");
const result = { home_goals: 1, away_goals: 0, home_scorers: [], away_scorers: [] };
const opener = match({ status: "Completed", result });
const started: LeagueData = { ...waiting, fixtures: [opener, match({ id: "return" })] };
const lastSeason = finalTable("abroad", "Coastal League");

function onDay(day: string, league = waiting): GameStateData {
  const game = career([league]);
  return { ...game, clock: { ...game.clock, current_date: `${day}T00:00:00Z` } };
}

function showFinalTable(game: GameStateData) {
  return renderHook(
    (current: GameStateData) =>
      useFinalTable(current, current.competitions?.find(({ id }) => id === "abroad") ?? null, [
        "abroad",
      ]),
    { initialProps: game },
  );
}

describe("useFinalTable", () => {
  /**
   * Given last season's final table on show
   * When the new season's first match is played without a new day, as an agent can do
   * Then the league shows its own table
   */
  it("gives way to the new season's first result on the same day", async () => {
    mockedInvoke.mockResolvedValueOnce(lastSeason).mockResolvedValueOnce(null);
    const page = showFinalTable(onDay("2027-04-15"));
    await waitFor(() => expect(page.result.current.finalTable?.league.season).toBe(2026));

    page.rerender(onDay("2027-04-15", started));

    await waitFor(() => expect(page.result.current.finalTable).toBeNull());
  });

  /**
   * Given a request for one day still on its way when the next day is answered with no final table
   * When the late answer arrives, and then another day passes
   * Then last season's table does not come back while the new answer loads
   */
  it("does not bring back a table from a request that came too late", async () => {
    let answerLate: (table: FinalTableData) => void = () => {};
    const late = new Promise<FinalTableData>((resolve) => {
      answerLate = resolve;
    });
    mockedInvoke
      .mockReturnValueOnce(late)
      .mockResolvedValueOnce(null)
      .mockReturnValueOnce(new Promise(() => {}));
    const page = showFinalTable(onDay("2027-04-14"));
    page.rerender(onDay("2027-04-15"));
    await waitFor(() => expect(page.result.current).toEqual({ finalTable: null, pending: null }));

    await act(async () => answerLate(lastSeason));
    page.rerender(onDay("2027-04-16"));

    expect(page.result.current.finalTable).toBeNull();
  });
});

describe("useCompetitionChoices", () => {
  /**
   * Given a league abroad listed for its final table
   * When its new season's first match is played without a new day
   * Then the list is asked for again, and the league no longer has a final table
   */
  it("asks again when a season gets its first result on the same day", async () => {
    const before = onDay("2027-04-15");
    const after = onDay("2027-04-15", started);
    mockedInvoke
      .mockResolvedValueOnce(viewOf(before, ["abroad"]))
      .mockResolvedValueOnce(viewOf(after, []));
    const page = renderHook((game: GameStateData) => useCompetitionChoices(game), {
      initialProps: before,
    });
    const finalTableIds = () => page.result.current.competitionsView?.final_table_competition_ids;
    await waitFor(() => expect(finalTableIds()).toEqual(["abroad"]));

    page.rerender(after);

    await waitFor(() => expect(finalTableIds()).toEqual([]));
  });

  /**
   * Given a page open on a league with one result
   * When a second comes in without a new day, as an agent can bring about
   * Then the league on the page has both
   */
  it("brings a later result of the same day", async () => {
    const before = onDay("2027-04-15", started);
    const bothPlayed = [opener, { ...opener, id: "return" }];
    const after = onDay("2027-04-15", { ...started, fixtures: bothPlayed });
    mockedInvoke.mockResolvedValueOnce(viewOf(before, [])).mockResolvedValueOnce(viewOf(after, []));
    const page = renderHook((game: GameStateData) => useCompetitionChoices(game), {
      initialProps: before,
    });
    const shown = () =>
      page.result.current.competitionsView?.competitions.find(({ id }) => id === "abroad");
    await waitFor(() => expect(shown()?.fixtures).toEqual(started.fixtures));

    page.rerender(after);

    await waitFor(() => expect(shown()?.fixtures).toEqual(bothPlayed));
  });
});
