import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";

import { resetMatchCommands } from "../components/match/matchCommands";
import MatchSimulation from "./MatchSimulation";
import { makeGameState, makeSnapshot } from "../test-utils/matchSimulationScreen";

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

/**
 * Joining a match the backend already holds: the screen is opened with no route state (the
 * dashboard sent the manager back to it) or with a route that kept a stale copy, and must open
 * where the match stands, for whoever manages or watches it.
 */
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
      expect(screen.getByTestId("halftime-important-events")).toHaveTextContent("Goal,YellowCard");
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
        return {
          game: makeGameState(),
          round_summary: null,
          cup_round_summaries: [],
          fired: false,
        };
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
      expect(screen.getByTestId("match-live-container")).toHaveAttribute("data-spectator", "true");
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
      expect(screen.getByTestId("match-live-container")).toHaveAttribute("data-user-side", "none");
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
      expect(screen.getByTestId("match-live-container")).toHaveAttribute("data-user-side", "none");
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
   * Given a route that carries the snapshot the match was started with, and a backend that has
   *       not yet said where the match stands
   * When the match screen mounts
   * Then it shows no match screen yet, and once the backend answers that the match has not
   *      kicked off it shows the pre-match setup: nothing can be pressed on a copy that may be
   *      stale, so a late answer never moves the screen from under the manager.
   */
  it("shows no controls until the backend has said where the match stands", async (): Promise<void> => {
    locationState = { mode: "live", snapshot: makeSnapshot() };
    let answerSnapshot: (snapshot: unknown) => void = () => {};
    mockedInvoke.mockImplementation((command: string) =>
      command === "get_match_snapshot"
        ? new Promise((resolve) => {
            answerSnapshot = resolve;
          })
        : Promise.resolve(undefined),
    );

    render(<MatchSimulation />);

    await waitFor((): void => {
      expect(mockedInvoke).toHaveBeenCalledWith("get_match_snapshot");
    });
    expect(screen.queryByTestId("prematch")).toBeNull();

    answerSnapshot(makeSnapshot());

    await waitFor((): void => {
      expect(screen.getByTestId("prematch")).toBeInTheDocument();
    });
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
