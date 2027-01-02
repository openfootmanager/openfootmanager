import { createSeasonContext } from "../../test-utils/factories";
import { describe, expect, it, vi, beforeEach } from "vitest";
import { act, renderHook, waitFor } from "@testing-library/react";

import { fetchCompetitionsView } from "../../services/competitionsService";
import { useTournamentsData } from "./useTournamentsData";
import type { GameStateData, LeagueData } from "../../store/gameStore";
import type { CompetitionsView } from "../../services/competitionsService";

vi.mock("../../services/competitionsService", () => ({
  fetchCompetitionsView: vi.fn(),
}));

const mockedFetch = vi.mocked(fetchCompetitionsView);

function competition(id: string, over: Partial<LeagueData> = {}): LeagueData {
  return {
    id,
    name: id,
    season: 2026,
    fixtures: [],
    standings: [],
    participant_ids: [],
    ...over,
  } as unknown as LeagueData;
}

function gameState(over: Partial<GameStateData> = {}): GameStateData {
  return {
    clock: { current_date: "2026-08-01" },
    manager: { team_id: "team-1" },
    teams: [{ id: "team-1", name: "Alpha FC" }],
    national_teams: [],
    players: [],
    competitions: [competition("league-1")],
    followed_competition_ids: ["league-1"],
    season_context: createSeasonContext(),
    ...over,
  } as unknown as GameStateData;
}

/** A slice payload; every field overrides its gameState counterpart. */
function slice(over: Partial<CompetitionsView> = {}): CompetitionsView {
  return {
    competitions: [competition("league-1")],
    team_names: {},
    national_team_names: {},
    national_team_name_keys: {},
    player_names: {},
    top_scorers: {},
    world_cup_champions: [],
    manager_team_id: null,
    user_competition_id: null,
    followed_competition_ids: [],
    final_table_competition_ids: [],
    ...over,
  };
}

beforeEach(() => {
  mockedFetch.mockReset();
  mockedFetch.mockReturnValue(new Promise(() => {}));
});

describe("useTournamentsData", () => {
  const cupFirst = [
    competition("cup", { kind: "Cup", participant_ids: ["team-1"] }),
    competition("league", { kind: "League", participant_ids: ["team-1"] }),
  ];

  /**
   * Given the game identifies the league and lists a cup first
   * When the competitions view is still loading
   * Then the page already shows the league.
   */
  it("uses the game's competition while waiting for the view", () => {
    const state = gameState({
      competitions: cupFirst,
      league: competition("league"),
      followed_competition_ids: ["cup", "league"],
    });

    const { result } = renderHook(() => useTournamentsData(state));

    expect(result.current.league?.id).toBe("league");
  });

  /**
   * Given the club's cup is first while the page loads
   * When the competitions view identifies the league
   * Then the league replaces the temporary choice.
   */
  it("opens on the club's league even when its cup is listed first", async () => {
    const state = gameState({ competitions: cupFirst, followed_competition_ids: [] });
    mockedFetch.mockResolvedValue(
      slice({ competitions: cupFirst, manager_team_id: "team-1", user_competition_id: "league" }),
    );

    const { result } = renderHook(() => useTournamentsData(state));

    await waitFor(() => expect(result.current.league?.id).toBe("league"));
  });

  /**
   * Given the backend's leading scorers of a league, two of them level on goals
   * When the page waits for the competitions view, and then has it
   * Then it has no list at first, which is not an empty one, and then the backend's in its order
   */
  it("takes the leading scorers from the view, in its order", async () => {
    const named = (full_name: string) => ({
      match_name: full_name,
      full_name,
      team_id: null,
      team_name: null,
    });
    mockedFetch.mockResolvedValue(
      slice({
        player_names: { abel: named("Abel"), zico: named("Zico") },
        top_scorers: {
          "league-1": [
            { player_id: "zico", goals: 4 },
            { player_id: "abel", goals: 4 },
          ],
        },
      }),
    );

    const state = gameState();
    const { result } = renderHook(() => useTournamentsData(state));
    expect(result.current.topScorers).toBeNull();

    await waitFor(() =>
      expect(result.current.topScorers?.map((scorer) => scorer.playerId)).toEqual(["zico", "abel"]),
    );
  });

  /**
   * Given the club's league is the default
   * When the manager picks the cup before the competitions view arrives
   * Then the cup stays open after the reply.
   */
  it("keeps a cup picked while the page is loading", async () => {
    const state = gameState({ competitions: cupFirst, followed_competition_ids: [] });
    mockedFetch.mockResolvedValue(
      slice({
        competitions: cupFirst,
        manager_team_id: "team-1",
        user_competition_id: "league",
        team_names: { "team-1": "Alpha" },
      }),
    );

    const { result } = renderHook(() => useTournamentsData(state));
    act(() => result.current.setSelectedCompetitionId("cup"));

    await waitFor(() => expect(result.current.teamNames["team-1"]).toBe("Alpha"));
    expect(result.current.league?.id).toBe("cup");
  });

  /**
   * Given a manager who takes over, between seasons, a club promoted from a league the career does
   *       not follow
   * When the competitions view says its own table is that league's final one
   * Then the page opens on it, and not on the league the club is in now.
   */
  it("opens on the final table of an unfollowed league the club finished in", async () => {
    const competitions = [
      competition("first", { kind: "League", participant_ids: ["team-1"] }),
      competition("second", { kind: "League" }),
    ];
    mockedFetch.mockResolvedValue(
      slice({
        competitions,
        manager_team_id: "team-1",
        user_competition_id: "second",
        followed_competition_ids: ["first"],
        final_table_competition_ids: ["first", "second"],
      }),
    );

    const { result } = renderHook(() => useTournamentsData(gameState()));

    await waitFor(() => expect(result.current.league?.id).toBe("second"));
  });

  /**
   * Given a league the career does not follow, renewed with no result yet
   * When the competitions view says it shows last season's final table
   * Then the picker offers it, after the usual choices, and not the ones with nothing to show
   */
  it("offers an unfollowed league for its final table", async () => {
    const competitions = [competition("league-1"), competition("abroad"), competition("elsewhere")];
    mockedFetch.mockResolvedValue(
      slice({
        competitions,
        followed_competition_ids: ["league-1"],
        final_table_competition_ids: ["abroad"],
      }),
    );

    const { result } = renderHook(() => useTournamentsData(gameState({ competitions })));

    await waitFor(() =>
      expect(result.current.selectableCompetitions.map((c) => c.id)).toEqual([
        "league-1",
        "abroad",
      ]),
    );
  });

  /**
   * Given a career following only the club's cup
   * When the competitions view names its unfollowed league
   * Then the first club competition stays open and the league remains available.
   */
  it("keeps the previous default when the league is not followed", async () => {
    mockedFetch.mockResolvedValue(
      slice({
        competitions: cupFirst,
        manager_team_id: "team-1",
        user_competition_id: "league",
        followed_competition_ids: ["cup"],
      }),
    );

    const { result } = renderHook(() => useTournamentsData(gameState()));

    await waitFor(() => expect(result.current.shownCompetitions).toEqual(cupFirst));
    expect(result.current.league?.id).toBe("cup");
  });

  /**
   * Given the manager left the club while the page was loading
   * When the competitions view reports no club
   * Then the first followed competition opens even if the former club plays elsewhere.
   */
  it("opens the first followed competition between jobs", async () => {
    const competitions = [competition("abroad"), ...cupFirst];
    mockedFetch.mockResolvedValue(slice({ competitions, manager_team_id: null }));

    const { result } = renderHook(() => useTournamentsData(gameState()));

    await waitFor(() => expect(result.current.league?.id).toBe("abroad"));
    expect(result.current.userTeamId).toBeNull();
  });

  it("names teams from gameState until the slice arrives", () => {
    const { result } = renderHook(() => useTournamentsData(gameState()));

    expect(result.current.teamNames).toEqual({ "team-1": "Alpha FC" });
    expect(result.current.userTeamId).toBe("team-1");
  });

  it("prefers the slice's names once it arrives", async () => {
    mockedFetch.mockResolvedValue(
      slice({
        team_names: { "team-1": "Alpha Football Club" },
        manager_team_id: "team-9",
      }),
    );

    const { result } = renderHook(() => useTournamentsData(gameState()));

    await waitFor(() =>
      expect(result.current.teamNames).toEqual({
        "team-1": "Alpha Football Club",
      }),
    );
    expect(result.current.userTeamId).toBe("team-9");
  });

  it("refetches the slice when the game clock advances", async () => {
    mockedFetch.mockResolvedValue(slice());

    const { rerender } = renderHook(({ state }) => useTournamentsData(state), {
      initialProps: { state: gameState() },
    });
    await waitFor(() => expect(mockedFetch).toHaveBeenCalledTimes(1));

    rerender({
      state: gameState({
        clock: { current_date: "2026-08-02" },
      } as Partial<GameStateData>),
    });

    await waitFor(() => expect(mockedFetch).toHaveBeenCalledTimes(2));
  });

  /**
   * Given a manager without a club has Tournaments open
   * When the manager takes a job on the same day
   * Then the page shows the new club's league.
   */
  it("shows the new club's league when the manager takes a job that day", async () => {
    const league = competition("league-2", { kind: "League", participant_ids: ["team-1"] });
    const competitions = [competition("league-1"), league];
    const between = { team_id: null } as unknown as GameStateData["manager"];
    mockedFetch.mockResolvedValueOnce(
      slice({
        competitions,
        followed_competition_ids: ["league-1"],
        team_names: { "team-1": "Alpha" },
      }),
    );
    const { result, rerender } = renderHook(({ state }) => useTournamentsData(state), {
      initialProps: { state: gameState({ competitions, manager: between }) },
    });
    await waitFor(() => expect(result.current.teamNames["team-1"]).toBe("Alpha"));
    expect(result.current.userTeamId).toBeNull();

    mockedFetch.mockResolvedValueOnce(
      slice({
        competitions,
        followed_competition_ids: ["league-1"],
        manager_team_id: "team-1",
        user_competition_id: "league-2",
      }),
    );
    rerender({ state: gameState({ competitions }) });

    await waitFor(() => expect(result.current.userTeamId).toBe("team-1"));
    expect(result.current.shownCompetitions.map((shown) => shown.id)).toContain("league-2");
  });

  /**
   * Given a manager without a club has Tournaments open
   * When the manager takes a job on the same day and the page can't load again
   * Then the page shows the new club's league from the game it has in memory.
   */
  it("drops the answer from before the job when the new one fails to load", async () => {
    const league = competition("league-2", { kind: "League", participant_ids: ["team-1"] });
    const competitions = [competition("league-1"), league];
    const between = { team_id: null } as unknown as GameStateData["manager"];
    mockedFetch.mockResolvedValueOnce(
      slice({
        competitions,
        followed_competition_ids: ["league-1"],
        team_names: { "team-1": "Alpha" },
      }),
    );
    const { result, rerender } = renderHook(({ state }) => useTournamentsData(state), {
      initialProps: { state: gameState({ competitions, manager: between }) },
    });
    await waitFor(() => expect(result.current.teamNames["team-1"]).toBe("Alpha"));

    mockedFetch.mockRejectedValueOnce(new Error("no answer"));
    rerender({ state: gameState({ competitions, followed_competition_ids: ["league-1"] }) });

    await waitFor(() => expect(result.current.userTeamId).toBe("team-1"));
    expect(result.current.shownCompetitions.map((shown) => shown.id)).toContain("league-2");
  });

  // An empty active list means "no filter applied yet", not "nothing active" —
  // filtering on it would blank the screen while the slice is still loading.
  it("treats an empty active list as every competition", () => {
    const { result } = renderHook(() =>
      useTournamentsData(
        gameState({
          competitions: [competition("a"), competition("b")],
          followed_competition_ids: [],
        }),
      ),
    );

    expect(result.current.shownCompetitions.map((c) => c.id)).toEqual(["a", "b"]);
  });

  it("shows only the competitions listed as active", () => {
    const { result } = renderHook(() =>
      useTournamentsData(
        gameState({
          competitions: [competition("a"), competition("b")],
          followed_competition_ids: ["b"],
        }),
      ),
    );

    expect(result.current.shownCompetitions.map((c) => c.id)).toEqual(["b"]);
  });

  /**
   * Given a career that follows only a cup the managed club is not in
   * When the tournaments screen opens
   * Then the club's own league is listed too, and is the one on show.
   */
  it("lists the managed club's league though the career does not follow it", () => {
    const { result } = renderHook(() =>
      useTournamentsData(
        gameState({
          competitions: [
            competition("cup"),
            competition("league", { participant_ids: ["team-1"] }),
            competition("abroad"),
          ],
          followed_competition_ids: ["cup"],
        }),
      ),
    );

    expect(result.current.shownCompetitions.map((c) => c.id)).toEqual(["cup", "league"]);
    expect(result.current.league?.id).toBe("league");
  });

  // With nothing selected, the competition the player is actually in wins over
  // whichever happens to sort first.
  it("opens on a competition the managed club is in", () => {
    const { result } = renderHook(() =>
      useTournamentsData(
        gameState({
          competitions: [
            competition("cup"),
            competition("league", { participant_ids: ["team-1"] }),
          ],
          followed_competition_ids: ["cup", "league"],
        }),
      ),
    );

    expect(result.current.league?.id).toBe("league");
  });

  it("falls back to the first followed competition when the club is in none", () => {
    const { result } = renderHook(() =>
      useTournamentsData(
        gameState({
          competitions: [competition("cup"), competition("plate")],
          followed_competition_ids: ["cup", "plate"],
        }),
      ),
    );

    expect(result.current.league?.id).toBe("cup");
  });

  it("follows the competition the player picks", () => {
    const { result } = renderHook(() =>
      useTournamentsData(
        gameState({
          competitions: [competition("cup"), competition("plate")],
          followed_competition_ids: ["cup", "plate"],
        }),
      ),
    );

    act(() => result.current.setSelectedCompetitionId("plate"));

    expect(result.current.league?.id).toBe("plate");
  });

  // A selection can outlive the competition it points at — a cup ends, a season
  // rolls over — and must not leave the screen pointing at nothing.
  it("moves the selection on when the chosen competition stops being active", () => {
    const { result, rerender } = renderHook(({ state }) => useTournamentsData(state), {
      initialProps: {
        state: gameState({
          competitions: [competition("cup"), competition("plate")],
          followed_competition_ids: ["cup", "plate"],
        }),
      },
    });
    act(() => result.current.setSelectedCompetitionId("plate"));
    expect(result.current.league?.id).toBe("plate");

    rerender({
      state: gameState({
        competitions: [competition("cup")],
        followed_competition_ids: ["cup"],
      }),
    });

    expect(result.current.league?.id).toBe("cup");
  });

  it("names the reigning champion of a World Cup's season", async () => {
    mockedFetch.mockResolvedValue(
      slice({
        competitions: [competition("wc", { kind: "InternationalNation" } as Partial<LeagueData>)],
        followed_competition_ids: ["wc"],
        world_cup_champions: [
          { year: 2026, nation_name: "Brazil" },
          { year: 2022, nation_name: "Argentina" },
        ] as CompetitionsView["world_cup_champions"],
      }),
    );

    const { result } = renderHook(() => useTournamentsData(gameState()));

    await waitFor(() => expect(result.current.worldCupChampion?.nation_name).toBe("Brazil"));
  });

  it("names no champion for a competition that is not a World Cup", async () => {
    mockedFetch.mockResolvedValue(
      slice({
        world_cup_champions: [
          { year: 2026, nation_name: "Brazil" },
        ] as CompetitionsView["world_cup_champions"],
      }),
    );

    const { result } = renderHook(() => useTournamentsData(gameState()));

    await waitFor(() => expect(result.current.league?.id).toBe("league-1"));
    expect(result.current.worldCupChampion).toBeNull();
  });
});

/** Given identical club and date, when the career changes, then stale fixture names disappear. */
it("uses the new career's team names until its competitions arrive", async () => {
  mockedFetch.mockResolvedValueOnce(slice({ team_names: { "team-1": "Old Town" } }));
  const { result, rerender } = renderHook(
    (token: number) => useTournamentsData(gameState({ career_token: token })),
    { initialProps: 11 },
  );
  await waitFor(() => expect(result.current.teamNames["team-1"]).toBe("Old Town"));

  rerender(12);

  expect(result.current.teamNames["team-1"]).toBe("Alpha FC");
  expect(mockedFetch).toHaveBeenCalledTimes(2);
});
