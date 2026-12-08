import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";

import { resetMatchCommands } from "../components/match/matchCommands";
import MatchSimulation from "./MatchSimulation";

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

vi.mock("../components/match/PreMatchSetup", () => ({
  default: ({
    snapshot,
    onStart,
  }: {
    snapshot: { home_team: { name: string } };
    onStart?: () => void;
  }) => (
    <div data-testid="prematch">
      {snapshot.home_team.name}
      <button type="button" data-testid="prematch-start" onClick={onStart}>
        Start
      </button>
    </div>
  ),
}));

vi.mock("../components/match/MatchLive", () => ({
  default: ({
    snapshot,
    userSide,
    isSpectator,
    preferredSpeed,
    onPreferredSpeedChange,
    onSnapshotUpdate,
    onHalfTime,
    onFullTime,
  }: {
    snapshot: { home_team: { name: string } };
    userSide?: string | null;
    isSpectator?: boolean;
    preferredSpeed?: string;
    onPreferredSpeedChange?: (speed: string) => void;
    onSnapshotUpdate?: (snapshot: Record<string, unknown>) => void;
    onHalfTime?: () => void;
    onFullTime?: () => void;
  }) => (
    <div
      data-testid="match-live-container"
      data-preferred-speed={preferredSpeed ?? "normal"}
      data-user-side={userSide ?? "none"}
      data-spectator={String(isSpectator)}
    >
      {snapshot.home_team.name}
      {/* The step that reaches half time: the snapshot says so before the screen is handed over. */}
      <button
        type="button"
        data-testid="match-report-halftime-snapshot"
        onClick={() => onSnapshotUpdate?.({ ...snapshot, phase: "HalfTime" })}
      >
        Reach Half Time
      </button>
      <button type="button" data-testid="match-live" onClick={onFullTime}>
        Full Time
      </button>
      <button type="button" data-testid="match-trigger-halftime" onClick={onHalfTime}>
        Half Time
      </button>
      <button
        type="button"
        data-testid="match-trigger-speed-fast"
        onClick={() => onPreferredSpeedChange?.("fast")}
      >
        Fast
      </button>
    </div>
  ),
}));

vi.mock("../components/match/HalfTimeBreak", () => ({
  default: ({
    isSpectator,
    onResume,
    importantEvents,
  }: {
    isSpectator?: boolean;
    onResume?: () => void;
    importantEvents?: { event_type: string }[];
  }) => (
    <div data-testid="halftime" data-spectator={String(isSpectator)}>
      <div data-testid="halftime-important-events">
        {(importantEvents ?? []).map((event) => event.event_type).join(",")}
      </div>
      <button type="button" data-testid="halftime-resume" onClick={onResume}>
        Resume
      </button>
    </div>
  ),
}));

vi.mock("../components/match/PostMatchScreen", () => ({
  default: ({ onContinue, onFinish }: { onContinue?: () => void; onFinish?: () => void }) => (
    <div>
      <button type="button" data-testid="postmatch-continue" onClick={onContinue}>
        Continue
      </button>
      <button type="button" data-testid="postmatch-finish" onClick={onFinish}>
        Finish Match
      </button>
    </div>
  ),
}));

vi.mock("../components/match/RoundDigestScreen", () => ({
  default: ({
    roundSummary,
    currentFixture,
    onPressConference,
    onFinish,
  }: {
    roundSummary?: unknown;
    currentFixture?: { id: string } | null;
    onPressConference?: () => void;
    onFinish?: () => void;
  }) => (
    <div>
      <div data-testid="digest-round-summary">
        {roundSummary ? JSON.stringify(roundSummary) : "null"}
      </div>
      <div data-testid="digest-fixture">{currentFixture?.id ?? "none"}</div>
      <button type="button" data-testid="digest-press" onClick={onPressConference}>
        Press Conference
      </button>
      <button type="button" data-testid="digest-finish" onClick={onFinish}>
        Skip
      </button>
    </div>
  ),
}));

vi.mock("../components/match/PressConference", () => ({
  default: () => <div data-testid="press" />,
}));

const mockedInvoke = vi.mocked(invoke);

function makeEnginePlayer(
  overrides: Partial<Record<string, unknown>> = {},
): Record<string, unknown> {
  return {
    id: "p1",
    name: "Player One",
    position: "Goalkeeper",
    condition: 100,
    pace: 50,
    stamina: 50,
    strength: 50,
    agility: 50,
    passing: 50,
    shooting: 50,
    tackling: 50,
    dribbling: 50,
    defending: 50,
    positioning: 50,
    vision: 50,
    decisions: 50,
    composure: 50,
    aggression: 50,
    teamwork: 50,
    leadership: 50,
    handling: 50,
    reflexes: 50,
    aerial: 50,
    traits: [],
    ...overrides,
  };
}

function makeSnapshot(overrides: Partial<Record<string, unknown>> = {}): Record<string, unknown> {
  return {
    phase: "PreKickOff",
    current_minute: 0,
    home_score: 0,
    away_score: 0,
    possession: "Home",
    ball_zone: "Midfield",
    home_team: {
      id: "home1",
      name: "Home FC",
      formation: "4-4-2",
      play_style: "Balanced",
      players: [makeEnginePlayer({ id: "home-p1", name: "Home Keeper" })],
    },
    away_team: {
      id: "away1",
      name: "Away FC",
      formation: "4-4-2",
      play_style: "Balanced",
      players: [makeEnginePlayer({ id: "away-p1", name: "Away Keeper" })],
    },
    home_bench: [],
    away_bench: [],
    home_possession_pct: 50,
    away_possession_pct: 50,
    events: [],
    home_subs_made: 0,
    away_subs_made: 0,
    max_subs: 5,
    home_set_pieces: {
      free_kick_taker: null,
      corner_taker: null,
      penalty_taker: null,
      captain: null,
    },
    away_set_pieces: {
      free_kick_taker: null,
      corner_taker: null,
      penalty_taker: null,
      captain: null,
    },
    substitutions: [],
    allows_extra_time: false,
    home_yellows: {},
    away_yellows: {},
    sent_off: [],
    ...overrides,
  };
}

function makeGameState(): Record<string, unknown> {
  return {
    clock: {
      current_date: "2026-08-01",
      start_date: "2026-08-01",
    },
    manager: {
      id: "mgr1",
      first_name: "Test",
      last_name: "Manager",
      date_of_birth: "1980-01-01",
      nationality: "GB",
      reputation: 50,
      satisfaction: 50,
      fan_approval: 50,
      team_id: "home1",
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
      {
        id: "home1",
        name: "Home FC",
        short_name: "HOM",
        country: "England",
        city: "Home City",
        stadium_name: "Home Ground",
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
        starting_xi_ids: [],
        form: [],
        history: [],
      },
      {
        id: "away1",
        name: "Away FC",
        short_name: "AWY",
        country: "England",
        city: "Away City",
        stadium_name: "Away Ground",
        stadium_capacity: 20000,
        finance: 1000000,
        manager_id: null,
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
        colors: { primary: "#0000ff", secondary: "#ffffff" },
        starting_xi_ids: [],
        form: [],
        history: [],
      },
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

function makeGameStateWithFriendly(competition = "Friendly") {
  const base = makeGameState();
  return {
    ...base,
    league: {
      id: "league1",
      name: "Test League",
      fixtures: [
        {
          id: "fix1",
          competition,
          home_team_id: "home1",
          away_team_id: "away1",
          date: "2026-08-01",
          status: "Scheduled",
          result: null,
          round: 1,
          matchday: null,
        },
      ],
      standings: [],
      top_scorers: [],
    },
  };
}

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

  describe("on a match already under way", (): void => {
    const goal = {
      minute: 12,
      event_type: "Goal",
      side: "Home",
      zone: "AttackingThird",
      player_id: "home-p1",
      secondary_player_id: null,
    };
    const foul = { ...goal, minute: 20, event_type: "Foul", side: "Away", player_id: "away-p1" };
    const booking = { ...foul, minute: 21, event_type: "YellowCard" };

    /**
     * Given the backend holds a match in its second half, and the screen is opened with no route
     *       state (the dashboard sent the manager back to it)
     * When the match screen mounts
     * Then it opens on the live match, not on the pre-match setup of a game an hour old.
     */
    it("opens a match in its second half on the live screen", async (): Promise<void> => {
      mockedInvoke.mockResolvedValueOnce(
        makeSnapshot({ phase: "SecondHalf", current_minute: 61, home_score: 1 }),
      );

      render(<MatchSimulation />);

      await waitFor((): void => {
        expect(screen.getByTestId("match-live-container")).toBeInTheDocument();
      });
      expect(screen.queryByTestId("prematch")).toBeNull();
    });

    /**
     * Given the backend holds a match waiting at half time
     * When the match screen mounts
     * Then it opens on the half-time break, so the team talk is not skipped.
     */
    it("opens a match waiting at half time on the break", async (): Promise<void> => {
      mockedInvoke.mockResolvedValueOnce(makeSnapshot({ phase: "HalfTime", current_minute: 45 }));

      render(<MatchSimulation />);

      await waitFor((): void => {
        expect(screen.getByTestId("halftime")).toBeInTheDocument();
      });
      expect(screen.queryByTestId("prematch")).toBeNull();
    });

    /**
     * Given the backend holds a match at half time with a goal, a foul and a booking played
     * When the match screen mounts
     * Then the screens are handed the goal and the booking, as the live screen would have collected
     *      them, and not the foul: the break and the report would otherwise show an empty match.
     */
    it("carries the events that matter from before it was opened", async (): Promise<void> => {
      mockedInvoke.mockResolvedValueOnce(
        makeSnapshot({
          phase: "HalfTime",
          current_minute: 45,
          home_score: 1,
          events: [goal, foul, booking],
        }),
      );

      render(<MatchSimulation />);

      await waitFor((): void => {
        expect(screen.getByTestId("halftime-important-events")).toHaveTextContent(
          "Goal,YellowCard",
        );
      });
    });

    /**
     * Given the backend holds a match that reached the final whistle but was never finalized
     * When the match screen mounts
     * Then the match is finalized once and the report is shown: the live screen only finalizes on
     *      the step that ends a match, and this one has no step left to take.
     */
    it("finalizes a match that had already finished", async (): Promise<void> => {
      mockedInvoke.mockImplementation(async (command: string) => {
        if (command === "get_match_snapshot") {
          return makeSnapshot({ phase: "Finished", current_minute: 90, home_score: 2 });
        }
        if (command === "get_live_match_user_side") {
          return "Home";
        }
        if (command === "finish_live_match") {
          return { game: makeGameState(), round_summary: null };
        }
        throw new Error(`unexpected command ${command}`);
      });

      render(<MatchSimulation />);

      await waitFor((): void => {
        expect(screen.getByTestId("postmatch-continue")).toBeInTheDocument();
      });
      expect(
        mockedInvoke.mock.calls.filter(([command]) => command === "finish_live_match"),
      ).toHaveLength(1);
      expect(setGameStateMock).toHaveBeenCalledTimes(1);
    });

    /**
     * Answers as the backend does for a match it holds: the match as it stands, and the side the
     * user manages in it (`null` for a match they only watch).
     */
    function answerForHeldMatch(
      snapshot: Record<string, unknown>,
      userSide: "Home" | "Away" | null,
    ): void {
      mockedInvoke.mockImplementation(async (command: string) => {
        if (command === "get_match_snapshot") return snapshot;
        if (command === "get_live_match_user_side") return userSide;
        throw new Error(`unexpected command ${command}`);
      });
    }

    /** The game with the user managing a club that plays in neither side of the match. */
    function gameManagingAnotherClub(): Record<string, unknown> {
      const game = makeGameState();
      return { ...game, manager: { ...(game.manager as object), team_id: "elsewhere1" } };
    }

    /**
     * Given the backend holds a match of the user's own club that they chose to watch, at half
     *       time, and the screen is opened with no route state
     * When the match screen mounts
     * Then the break is shown as a watched one: the session manages no side for the user and would
     *      refuse every change the manager's controls sent.
     */
    it("opens a match the user only watches without the manager's controls", async (): Promise<void> => {
      answerForHeldMatch(makeSnapshot({ phase: "HalfTime", current_minute: 45 }), null);

      render(<MatchSimulation />);

      await waitFor((): void => {
        expect(screen.getByTestId("halftime")).toHaveAttribute("data-spectator", "true");
      });
    });

    /**
     * Given the backend holds a match the user manages the home side of, at half time
     * When the match screen mounts with no route state
     * Then the break is shown with the manager's controls.
     */
    it("opens a match the user manages with the manager's controls", async (): Promise<void> => {
      answerForHeldMatch(makeSnapshot({ phase: "HalfTime", current_minute: 45 }), "Home");

      render(<MatchSimulation />);

      await waitFor((): void => {
        expect(screen.getByTestId("halftime")).toHaveAttribute("data-spectator", "false");
      });
    });

    /**
     * Given the backend holds a watched match of the user's own club that has not kicked off
     * When the match screen mounts with no route state
     * Then it goes straight to the live screen, as a watched match does when it is started: the
     *      pre-match setup would offer an eleven nobody may change.
     */
    it("takes a watched match that has not kicked off straight to the live screen", async (): Promise<void> => {
      answerForHeldMatch(makeSnapshot(), null);

      render(<MatchSimulation />);

      await waitFor((): void => {
        expect(screen.getByTestId("match-live-container")).toHaveAttribute(
          "data-spectator",
          "true",
        );
      });
      expect(screen.queryByTestId("prematch")).toBeNull();
    });

    /**
     * Given the backend holds a match, and has not yet said whether the user manages it
     * When the match screen has the snapshot
     * Then it shows no match screen yet; once told the user manages the home side, it opens the
     *      pre-match setup. The manager's controls are never shown for a match they may not manage.
     */
    it("waits to be told whether the user manages the match before it shows it", async (): Promise<void> => {
      let tellUserSide: (side: "Home" | "Away" | null) => void = () => {};
      mockedInvoke.mockImplementation((command: string) => {
        if (command === "get_match_snapshot") return Promise.resolve(makeSnapshot());
        if (command === "get_live_match_user_side") {
          return new Promise((resolve) => {
            tellUserSide = resolve;
          });
        }
        return Promise.reject(new Error(`unexpected command ${command}`));
      });

      render(<MatchSimulation />);

      await waitFor((): void => {
        expect(mockedInvoke).toHaveBeenCalledWith("get_live_match_user_side");
      });
      expect(screen.queryByTestId("prematch")).toBeNull();
      expect(screen.queryByTestId("match-live-container")).toBeNull();

      tellUserSide("Home");

      await waitFor((): void => {
        expect(screen.getByTestId("prematch")).toBeInTheDocument();
      });
    });

    /**
     * Given the backend holds a match but refuses to say whether the user manages it
     * When the match screen mounts with no route state
     * Then the match still opens, as a managed one: the screen is not left on its loading state.
     */
    it("opens the match when the backend cannot say whether the user manages it", async (): Promise<void> => {
      const consoleWarnSpy = vi.spyOn(console, "warn").mockImplementation(() => {});
      try {
        mockedInvoke.mockImplementation(async (command: string) => {
          if (command === "get_match_snapshot") return makeSnapshot();
          throw "be.error.noActiveLiveMatch";
        });

        render(<MatchSimulation />);

        await waitFor((): void => {
          expect(screen.getByTestId("prematch")).toBeInTheDocument();
        });
      } finally {
        consoleWarnSpy.mockRestore();
      }
    });

    /**
     * Given a match this screen was sent to with its mode (the dashboard started it as a managed
     *       match)
     * When the match screen mounts
     * Then the backend is not asked whether the user manages it: the route already says.
     */
    it("does not ask whether the user manages a match whose mode the route gives", async (): Promise<void> => {
      locationState = { mode: "live", snapshot: makeSnapshot() };
      mockedInvoke.mockResolvedValue(makeSnapshot());

      render(<MatchSimulation />);

      await waitFor((): void => {
        expect(screen.getByTestId("prematch")).toBeInTheDocument();
      });
      expect(mockedInvoke).not.toHaveBeenCalledWith("get_live_match_user_side");
    });

    /**
     * Given the backend holds a match between two clubs the user does not manage, at half time
     * When the match screen mounts with no route state
     * Then it is shown on the live screen, whose next step plays on from the interval: the break
     *      screen is a dugout, and the user has none in this match.
     */
    it("watches a match between two other clubs through half time on the live screen", async (): Promise<void> => {
      gameStoreState = { gameState: gameManagingAnotherClub(), setGameState: setGameStateMock };
      answerForHeldMatch(makeSnapshot({ phase: "HalfTime", current_minute: 45 }), null);

      render(<MatchSimulation />);

      await waitFor((): void => {
        expect(screen.getByTestId("match-live-container")).toHaveAttribute(
          "data-user-side",
          "none",
        );
      });
      expect(screen.getByTestId("match-live-container")).toHaveAttribute("data-spectator", "true");
      expect(screen.queryByTestId("halftime")).toBeNull();
    });

    /**
     * Given a watched match between two clubs the user does not manage, on the live screen
     * When the live screen hands over at half time
     * Then the live screen is still shown, not an empty page: it plays on from the interval.
     */
    it("keeps a match between two other clubs on the live screen when it reaches half time", async (): Promise<void> => {
      gameStoreState = { gameState: gameManagingAnotherClub(), setGameState: setGameStateMock };
      locationState = { mode: "spectator", snapshot: makeSnapshot() };
      mockedInvoke.mockResolvedValue(makeSnapshot());

      render(<MatchSimulation />);

      await waitFor((): void => {
        expect(screen.getByTestId("match-live-container")).toBeInTheDocument();
      });
      fireEvent.click(screen.getByTestId("match-trigger-halftime"));

      await waitFor((): void => {
        expect(screen.getByTestId("match-live-container")).toHaveAttribute(
          "data-user-side",
          "none",
        );
      });
      expect(screen.queryByTestId("halftime")).toBeNull();
    });

    /**
     * Given the backend holds a match that reached the final whistle, and by the time the screen
     *       asks to finish it another match has taken its place, so the finish is refused
     * When the match screen mounts
     * Then it names the two clubs of the match it saw in the finish it sends, and on the refusal
     *      goes back to the dashboard: there is no match of its own left to show.
     */
    it("goes back to the dashboard when the finished match it joined is no longer in progress", async (): Promise<void> => {
      const consoleErrorSpy = vi.spyOn(console, "error").mockImplementation(() => {});
      try {
        mockedInvoke.mockImplementation(async (command: string) => {
          if (command === "get_match_snapshot") {
            return makeSnapshot({ phase: "Finished", current_minute: 90, home_score: 2 });
          }
          if (command === "get_live_match_user_side") return "Home";
          if (command === "finish_live_match") throw "be.error.noActiveLiveMatch";
          throw new Error(`unexpected command ${command}`);
        });

        render(<MatchSimulation />);

        await waitFor((): void => {
          expect(navigateMock).toHaveBeenCalledWith("/dashboard");
        });
        expect(mockedInvoke).toHaveBeenCalledWith("finish_live_match", {
          careerToken: 0,
          homeTeamId: "home1",
          awayTeamId: "away1",
        });
        expect(setGameStateMock).not.toHaveBeenCalled();
        expect(screen.queryByTestId("prematch")).toBeNull();
      } finally {
        consoleErrorSpy.mockRestore();
      }
    });

    /**
     * Given a route that still carries the snapshot the match was started with, before kick-off,
     *       and a backend whose match has since reached its second half (a history entry gone
     *       stale)
     * When the match screen mounts
     * Then it opens on the live match with the goal already scored: the stage it opens at is
     *      read from the match the backend holds, not from the copy the route kept.
     */
    it("opens at the stage the backend's match is at, not the route's stale copy", async (): Promise<void> => {
      locationState = { mode: "live", snapshot: makeSnapshot() };
      mockedInvoke.mockResolvedValue(
        makeSnapshot({ phase: "SecondHalf", current_minute: 61, home_score: 1, events: [goal] }),
      );

      render(<MatchSimulation />);

      await waitFor((): void => {
        expect(screen.getByTestId("match-live-container")).toBeInTheDocument();
      });
      expect(screen.queryByTestId("prematch")).toBeNull();
    });

    /**
     * Given a match opened before kick-off and started from the pre-match setup
     * When a step reaches half time and the snapshot says so, before the live screen hands over
     * Then the live screen stays: the phase places the screen once, when it opens, and the live
     *      screen's own hand-over (which holds the last event on screen first) does the rest.
     */
    it("places the screen by the phase only when it opens", async (): Promise<void> => {
      mockedInvoke.mockResolvedValueOnce(makeSnapshot());

      render(<MatchSimulation />);

      await waitFor((): void => {
        expect(screen.getByTestId("prematch-start")).toBeInTheDocument();
      });
      fireEvent.click(screen.getByTestId("prematch-start"));
      await waitFor((): void => {
        expect(screen.getByTestId("match-live-container")).toBeInTheDocument();
      });

      fireEvent.click(screen.getByTestId("match-report-halftime-snapshot"));

      expect(screen.getByTestId("match-live-container")).toBeInTheDocument();
      expect(screen.queryByTestId("halftime")).toBeNull();
    });
  });
});
