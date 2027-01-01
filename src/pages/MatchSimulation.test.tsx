import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";

import { resetMatchCommands } from "../components/match/matchCommands";
import MatchSimulation from "./MatchSimulation";
import {
  makeEnginePlayer,
  makeGameState,
  makeGameStateWithFriendly,
  makeSnapshot,
} from "../test-utils/matchSimulationScreen";

const navigateMock = vi.fn();
const setGameStateMock = vi.fn();
let locationState: unknown = null;
let gameStoreState: {
  gameState: Record<string, unknown> | null;
  setGameState: typeof setGameStateMock;
};

vi.mock("../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../test-utils/positionTable");
  return cannedPositionsModule();
});

vi.mock("../components/match/matchCommands", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../components/match/matchCommands")>();
  return { ...actual, resetMatchCommands: vi.fn(actual.resetMatchCommands) };
});

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

vi.mock("react-router-dom", () => ({
  useNavigate: () => navigateMock,
  useLocation: () => ({ state: locationState }),
}));

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => {} },
  useTranslation: () => ({
    t: (key: string, fallback?: string) => fallback ?? key,
    i18n: { language: "en" },
  }),
}));

vi.mock("../store/gameStore", () => ({
  useGameStore: Object.assign(() => gameStoreState, { getState: () => gameStoreState }),
}));

vi.mock("../store/settingsStore", () => ({
  useSettingsStore: () => ({
    settings: { match_speed: "normal" },
  }),
}));

vi.mock("../components/match/PreMatchSetup", async () =>
  (await import("../test-utils/matchSimulationScreen")).preMatchSetupModule(),
);
vi.mock("../components/match/MatchLive", async () =>
  (await import("../test-utils/matchSimulationScreen")).matchLiveModule(),
);
vi.mock("../components/match/HalfTimeBreak", async () =>
  (await import("../test-utils/matchSimulationScreen")).halfTimeBreakModule(),
);
vi.mock("../components/match/PostMatchScreen", async () =>
  (await import("../test-utils/matchSimulationScreen")).postMatchScreenModule(),
);
vi.mock("../components/match/RoundDigestScreen", async () =>
  (await import("../test-utils/matchSimulationScreen")).roundDigestScreenModule(),
);
vi.mock("../components/match/PressConference", async () =>
  (await import("../test-utils/matchSimulationScreen")).pressConferenceModule(),
);

const mockedInvoke = vi.mocked(invoke);

describe("MatchSimulation", (): void => {
  beforeEach(function resetState(): void {
    mockedInvoke.mockReset();
    navigateMock.mockReset();
    setGameStateMock.mockReset();
    vi.mocked(resetMatchCommands).mockClear();
    locationState = null;
    gameStoreState = {
      gameState: makeGameState(),
      setGameState: setGameStateMock,
    };
  });

  /**
   * Given no live snapshot yet
   * When the match screen renders
   * Then it says the game state is loading.
   */
  it("announces that the game state is loading", (): void => {
    mockedInvoke.mockReturnValue(new Promise(() => {}));

    render(<MatchSimulation />);

    expect(screen.getByRole("status")).toHaveTextContent("dashboard.loading");
  });

  /**
   * Given a match screen opens
   * When it mounts
   * Then the in-play command chain is started afresh, so a hung command from an earlier match
   *      cannot hold up this one.
   */
  it("starts a fresh command chain for each match screen", async (): Promise<void> => {
    mockedInvoke.mockResolvedValueOnce(makeSnapshot());

    render(<MatchSimulation />);

    await waitFor((): void => {
      expect(resetMatchCommands).toHaveBeenCalledTimes(1);
    });
  });

  it("renders the current live snapshot when get_match_snapshot succeeds", async (): Promise<void> => {
    mockedInvoke.mockResolvedValueOnce(makeSnapshot());

    render(<MatchSimulation />);

    await waitFor((): void => {
      expect(mockedInvoke).toHaveBeenCalledWith("get_match_snapshot");
    });

    await waitFor((): void => {
      expect(screen.getByTestId("prematch")).toHaveTextContent("Home FC");
    });
  });

  it("restores the live match session when no snapshot exists but fixture index is provided", async (): Promise<void> => {
    const consoleWarnSpy = vi.spyOn(console, "warn").mockImplementation(() => {});
    try {
      locationState = {
        fixtureIndex: 4,
        competitionId: "cup1",
        fixtureId: "cup-fix4",
        mode: "live",
        snapshot: makeSnapshot({
          allows_extra_time: true,
          home_team: {
            id: "home1",
            name: "Boot Snapshot FC",
            formation: "4-4-2",
            play_style: "Balanced",
            players: [makeEnginePlayer({ id: "boot-p1", name: "Boot Keeper" })],
          },
        }),
      };

      mockedInvoke.mockRejectedValueOnce(new Error("No active live match"));
      mockedInvoke.mockResolvedValueOnce(
        makeSnapshot({
          home_team: {
            id: "home1",
            name: "Restored FC",
            formation: "4-4-2",
            play_style: "Balanced",
            players: [makeEnginePlayer({ id: "restore-p1", name: "Restore Keeper" })],
          },
        }),
      );

      render(<MatchSimulation />);

      await waitFor((): void => {
        expect(mockedInvoke).toHaveBeenCalledWith("start_live_match", {
          careerToken: 0,
          allowsExtraTime: false,
          fixtureIndex: 4,
          competitionId: "cup1",
          fixtureId: "cup-fix4",
          mode: "live",
        });
      });

      expect(screen.getByTestId("prematch")).toHaveTextContent("Restored FC");
    } finally {
      consoleWarnSpy.mockRestore();
    }
  });

  it("moves spectators straight into the live match stage", async (): Promise<void> => {
    locationState = {
      mode: "spectator",
      snapshot: makeSnapshot(),
    };

    mockedInvoke.mockResolvedValueOnce(makeSnapshot());

    render(<MatchSimulation />);

    await waitFor((): void => {
      expect(screen.getByTestId("match-live-container")).toHaveTextContent("Home FC");
    });
  });

  it("navigates away from postmatch after the finalized game has been stored", async (): Promise<void> => {
    locationState = {
      mode: "spectator",
      snapshot: makeSnapshot(),
    };

    const finishedGame = makeGameState();
    mockedInvoke.mockResolvedValueOnce(makeSnapshot()).mockResolvedValueOnce({
      game: finishedGame,
      round_summary: {
        matchday: 1,
        is_complete: true,
        pending_fixture_count: 0,
        completed_results: [],
        standings_delta: [],
        notable_upset: null,
        top_scorer_delta: [],
      },
      cup_round_summaries: [],
      fired: false,
    });

    render(<MatchSimulation />);

    await waitFor((): void => {
      expect(screen.getByTestId("match-live-container")).toHaveTextContent("Home FC");
    });

    fireEvent.click(screen.getByTestId("match-live"));

    await waitFor((): void => {
      expect(mockedInvoke).toHaveBeenLastCalledWith("finish_live_match", {
        careerToken: 0,
        homeTeamId: "home1",
        awayTeamId: "away1",
      });
      expect(screen.getByTestId("postmatch-finish")).toBeInTheDocument();
    });

    expect(setGameStateMock).toHaveBeenCalledWith(finishedGame);

    fireEvent.click(screen.getByTestId("postmatch-finish"));

    await waitFor((): void => {
      expect(navigateMock).toHaveBeenCalledWith("/dashboard");
    });
  });

  /**
   * Given a managed match on the live screen, and a backend that refuses to finish it: another
   *       match took its place while the live screen held the final whistle on screen
   * When the live screen hands over at full time
   * Then the manager is taken back to the dashboard, with no game stored and no report shown:
   *      the live screen has stopped stepping by then, so staying on it would leave no way on.
   */
  it("goes back to the dashboard when the finish is refused at full time", async (): Promise<void> => {
    const consoleErrorSpy = vi.spyOn(console, "error").mockImplementation(() => {});
    try {
      locationState = { mode: "live", snapshot: makeSnapshot() };
      mockedInvoke.mockImplementation(async (command: string) => {
        if (command === "get_match_snapshot") return makeSnapshot();
        if (command === "finish_live_match") throw "be.error.noActiveLiveMatch";
        throw new Error(`unexpected command ${command}`);
      });
      render(<MatchSimulation />);
      await waitFor((): void => {
        expect(screen.getByTestId("prematch-start")).toBeInTheDocument();
      });
      fireEvent.click(screen.getByTestId("prematch-start"));
      await waitFor((): void => {
        expect(screen.getByTestId("match-live")).toBeInTheDocument();
      });

      fireEvent.click(screen.getByTestId("match-live"));

      await waitFor((): void => {
        expect(navigateMock).toHaveBeenCalledWith("/dashboard");
      });
      expect(mockedInvoke).toHaveBeenCalledWith("finish_live_match", {
        careerToken: 0,
        homeTeamId: "home1",
        awayTeamId: "away1",
      });
      expect(setGameStateMock).not.toHaveBeenCalled();
      expect(screen.queryByTestId("postmatch-continue")).toBeNull();
    } finally {
      consoleErrorSpy.mockRestore();
    }
  });

  it("finalizes the match on full time and passes the round summary into the digest screen", async (): Promise<void> => {
    locationState = {
      mode: "live",
      snapshot: makeSnapshot(),
    };

    const finishedGame = makeGameState();
    const roundSummary = {
      matchday: 1,
      is_complete: true,
      pending_fixture_count: 0,
      completed_results: [],
      standings_delta: [],
      notable_upset: null,
      top_scorer_delta: [],
    };
    mockedInvoke.mockResolvedValueOnce(makeSnapshot()).mockResolvedValueOnce({
      game: finishedGame,
      round_summary: roundSummary,
      cup_round_summaries: [],
      fired: false,
    });

    render(<MatchSimulation />);

    // Manager sees prematch; advance to live match
    await waitFor((): void => {
      expect(screen.getByTestId("prematch-start")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("prematch-start"));

    await waitFor((): void => {
      expect(screen.getByTestId("match-live-container")).toHaveTextContent("Home FC");
    });

    fireEvent.click(screen.getByTestId("match-live"));

    await waitFor((): void => {
      expect(mockedInvoke).toHaveBeenLastCalledWith("finish_live_match", {
        careerToken: 0,
        homeTeamId: "home1",
        awayTeamId: "away1",
      });
      expect(screen.getByTestId("postmatch-finish")).toBeInTheDocument();
    });

    expect(setGameStateMock).toHaveBeenCalledWith(finishedGame);

    // Manager clicks Continue → goes to digest
    fireEvent.click(screen.getByTestId("postmatch-continue"));

    await waitFor((): void => {
      expect(screen.getByTestId("digest-round-summary")).toBeInTheDocument();
    });

    expect(screen.getByTestId("digest-round-summary")).toHaveTextContent('"matchday":1');

    fireEvent.click(screen.getByTestId("digest-finish"));

    await waitFor((): void => {
      expect(navigateMock).toHaveBeenCalledWith("/dashboard");
    });
  });

  /**
   * Given a cup tie, which lives in the cup's competition and never in the league mirror, whose
   *       route carries its competition and fixture ids, while the league mirror holds a league
   *       match between other clubs at the route's index and the backend answers with a league
   *       round summary
   * When the match reaches the digest
   * Then the digest is given the cup tie as the match the user played, not that league match.
   */
  it("hands the digest the cup tie the route names, not the league match at its index", async (): Promise<void> => {
    const base = makeGameStateWithFriendly("League");
    const league = base.league;
    const otherLeagueMatch = {
      ...league.fixtures[0],
      id: "other-league-match",
      home_team_id: "x1",
      away_team_id: "y1",
    };
    const cupTie = { ...league.fixtures[0], id: "cup-tie", competition: "Cup" };
    locationState = {
      mode: "live",
      fixtureIndex: 0,
      competitionId: "cup1",
      fixtureId: "cup-tie",
      snapshot: makeSnapshot(),
    };
    gameStoreState = {
      gameState: {
        ...base,
        league: { ...league, fixtures: [otherLeagueMatch] },
        competitions: [
          { ...league, fixtures: [otherLeagueMatch] },
          { ...league, id: "cup1", name: "Cup", fixtures: [cupTie] },
        ],
      },
      setGameState: setGameStateMock,
    };
    mockedInvoke.mockResolvedValueOnce(makeSnapshot()).mockResolvedValueOnce({
      game: makeGameState(),
      round_summary: { matchday: 3, completed_results: [] },
    });

    render(<MatchSimulation />);

    await waitFor((): void => {
      expect(screen.getByTestId("prematch-start")).toBeInTheDocument();
    });
    fireEvent.click(screen.getByTestId("prematch-start"));
    await waitFor((): void => {
      expect(screen.getByTestId("match-live")).toBeInTheDocument();
    });
    fireEvent.click(screen.getByTestId("match-live"));
    await waitFor((): void => {
      expect(screen.getByTestId("postmatch-continue")).toBeInTheDocument();
    });
    fireEvent.click(screen.getByTestId("postmatch-continue"));

    await waitFor((): void => {
      expect(screen.getByTestId("digest-fixture")).toHaveTextContent("cup-tie");
    });
  });

  /**
   * Given a managed match the backend says the club lost, whatever the goals on the snapshot say
   * When the player goes from the post-match screen to the digest and on to the press conference
   * Then each of the three is given that same answer
   */
  it("hands the backend's result to the post-match, digest and press screens", async (): Promise<void> => {
    locationState = { mode: "live", snapshot: makeSnapshot() };
    mockedInvoke.mockResolvedValueOnce(makeSnapshot()).mockResolvedValueOnce({
      game: makeGameState(),
      round_summary: null,
      user_result: "loss",
    });
    render(<MatchSimulation />);
    fireEvent.click(await screen.findByTestId("prematch-start"));
    fireEvent.click(await screen.findByTestId("match-live"));

    expect(await screen.findByTestId("postmatch-result")).toHaveTextContent("loss");
    fireEvent.click(screen.getByTestId("postmatch-continue"));
    expect(await screen.findByTestId("digest-result")).toHaveTextContent("loss");
    fireEvent.click(screen.getByTestId("digest-press"));
    expect(await screen.findByTestId("press")).toHaveTextContent("loss");
  });

  it("preserves user-selected match speed from first half into second half", async (): Promise<void> => {
    const mockedInvoke = vi.mocked(invoke);
    mockedInvoke.mockResolvedValueOnce(makeSnapshot());

    render(<MatchSimulation />);

    // Advance to the first-half live match view.
    await waitFor((): void => {
      expect(screen.getByTestId("prematch-start")).toBeInTheDocument();
    });
    fireEvent.click(screen.getByTestId("prematch-start"));

    await waitFor((): void => {
      expect(screen.getByTestId("match-live-container")).toBeInTheDocument();
    });

    // Initial preferred speed comes from settings ("normal").
    expect(screen.getByTestId("match-live-container")).toHaveAttribute(
      "data-preferred-speed",
      "normal",
    );

    // User selects fast speed during first half.
    fireEvent.click(screen.getByTestId("match-trigger-speed-fast"));

    // Trigger half-time transition.
    fireEvent.click(screen.getByTestId("match-trigger-halftime"));

    await waitFor((): void => {
      expect(screen.getByTestId("halftime")).toBeInTheDocument();
    });

    // Resume from half-time — advances to second_half stage.
    fireEvent.click(screen.getByTestId("halftime-resume"));

    // The remounted MatchLive for second half must carry the user's preferred speed.
    await waitFor((): void => {
      expect(screen.getByTestId("match-live-container")).toHaveAttribute(
        "data-preferred-speed",
        "fast",
      );
    });
  });

  describe("on a reloaded page", (): void => {
    /**
     * Given the page was reloaded during a match: the store is empty, and the route still names
     *       the fixture, because the webview keeps a history entry's state across a reload
     * When the match screen mounts
     * Then it goes to the main menu, which asks the backend for the career it still holds, and it
     *      asks the backend for nothing itself: with no game it has no career token to restore or
     *      start a match with.
     */
    it("returns to the main menu when the store holds no game", async (): Promise<void> => {
      gameStoreState = { gameState: null, setGameState: setGameStateMock };
      locationState = {
        fixtureIndex: 0,
        competitionId: "league1",
        fixtureId: "fix1",
        mode: "live",
      };
      mockedInvoke.mockRejectedValue("be.error.noActiveLiveMatch");

      render(<MatchSimulation />);

      await waitFor((): void => {
        expect(navigateMock).toHaveBeenCalledWith("/");
      });
      expect(navigateMock).toHaveBeenCalledTimes(1);
      expect(mockedInvoke).not.toHaveBeenCalled();
    });
  });
});
