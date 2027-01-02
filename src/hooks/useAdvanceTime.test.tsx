import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useState, type JSX } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";

import type { GameStateData } from "../store/gameStore";
import { useAdvanceTime } from "./useAdvanceTime";

const navigateMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

vi.mock("react-router-dom", () => ({
  useNavigate: () => navigateMock,
}));

const mockedInvoke = vi.mocked(invoke);

function HookHarness(props: {
  defaultMatchMode?: "live" | "spectator" | "delegate";
  hasMatchToday: boolean;
  /** The "Continue skips to the next event" setting: Continue runs the day-by-day digest. */
  continueToNextEvent?: boolean;
  onAutoSaveFailed?: (error: string) => void;
}): JSX.Element {
  const [, setGameState] = useState<GameStateData | null>(null);
  const {
    blockerModal,
    digestEntries,
    digestStopReason,
    handleConfirmMatch,
    handleContinue,
    handleSkipToMatchDay,
    showMatchConfirm,
  } = useAdvanceTime(
    (state) => setGameState(state),
    props.hasMatchToday,
    props.defaultMatchMode,
    true,
    false,
    props.continueToNextEvent ?? false,
    props.onAutoSaveFailed,
  );

  return (
    <div>
      <button type="button" onClick={() => void handleContinue()}>
        Continue
      </button>
      <button type="button" onClick={handleConfirmMatch}>
        Confirm Match
      </button>
      <button type="button" onClick={() => void handleSkipToMatchDay()}>
        Skip
      </button>
      <div data-testid="show-match-confirm">{String(showMatchConfirm)}</div>
      <div data-testid="blocker-count">{blockerModal?.blockers.length ?? 0}</div>
      <output aria-label="Digest days">{digestEntries.length}</output>
      <div data-testid="digest-stop">{digestStopReason?.kind ?? "none"}</div>
    </div>
  );
}

describe("useAdvanceTime", (): void => {
  beforeEach(function resetMocks(): void {
    mockedInvoke.mockReset();
    navigateMock.mockReset();
  });

  it("shows match confirmation before advancing on match day", async (): Promise<void> => {
    render(<HookHarness hasMatchToday defaultMatchMode="live" />);

    fireEvent.click(screen.getByRole("button", { name: "Continue" }));

    await waitFor((): void => {
      expect(screen.getByTestId("show-match-confirm")).toHaveTextContent("true");
    });

    expect(mockedInvoke).not.toHaveBeenCalled();
  });

  it("navigates to the live match with snapshot and fixture state after confirmation", async (): Promise<void> => {
    const snapshot = {
      phase: "PreKickOff",
      current_minute: 0,
      home_score: 0,
      away_score: 0,
      possession: "Home",
      ball_zone: "Midfield",
    };

    mockedInvoke.mockResolvedValueOnce({
      action: "live_match",
      fixture_index: 7,
      competition_id: "cup1",
      fixture_id: "cup-fix7",
      mode: "live",
      snapshot,
    });

    render(<HookHarness hasMatchToday defaultMatchMode="live" />);

    fireEvent.click(screen.getByRole("button", { name: "Continue" }));
    fireEvent.click(screen.getByRole("button", { name: "Confirm Match" }));

    await waitFor((): void => {
      expect(mockedInvoke).toHaveBeenCalledWith("advance_time_with_mode", {
        careerToken: 0,
        mode: "live",
      });
    });

    expect(navigateMock).toHaveBeenCalledWith("/match", {
      state: {
        fixtureIndex: 7,
        competitionId: "cup1",
        fixtureId: "cup-fix7",
        mode: "live",
        snapshot,
      },
    });
  });

  // Given a match day whose live match is forfeited, because a side has nobody to field (#806)
  // When the manager confirms the match
  // Then the dashboard shows what the day brought, and no match screen opens
  it("shows the day's digest when the confirmed match was forfeited", async (): Promise<void> => {
    mockedInvoke.mockResolvedValueOnce({
      action: "advanced",
      game: {
        clock: { current_date: "2026-07-02T00:00:00Z", start_date: "2026-07-01T00:00:00Z" },
        manager: { team_id: "team-1" },
        teams: [],
        players: [],
        news: [],
        messages: [],
        league: null,
      } as unknown as GameStateData,
      results: [],
    });

    render(<HookHarness hasMatchToday defaultMatchMode="live" />);

    fireEvent.click(screen.getByRole("button", { name: "Continue" }));
    fireEvent.click(screen.getByRole("button", { name: "Confirm Match" }));

    await waitFor((): void => {
      expect(screen.getByRole("status", { name: "Digest days" })).toHaveTextContent("1");
    });
    expect(navigateMock).not.toHaveBeenCalled();
  });

  it("checks blocking actions before a normal continue and stops when blockers exist", async (): Promise<void> => {
    mockedInvoke.mockResolvedValueOnce([
      {
        id: "injured_xi",
        severity: "warn",
        tab: "Squad",
        text_key: "notifications.blockers.injuredXi",
        text_params: { count: "1", players: "Barbosa" },
      },
    ]);

    render(<HookHarness hasMatchToday={false} defaultMatchMode="spectator" />);

    fireEvent.click(screen.getByRole("button", { name: "Continue" }));

    await waitFor((): void => {
      expect(mockedInvoke).toHaveBeenCalledWith("check_blocking_actions");
      expect(screen.getByTestId("blocker-count")).toHaveTextContent("1");
    });

    expect(mockedInvoke).toHaveBeenCalledTimes(1);
    expect(navigateMock).not.toHaveBeenCalled();
  });

  it("advances time on a normal day when blocker checks return empty", async (): Promise<void> => {
    const advancedGame = {
      clock: {
        current_date: "2026-07-02",
        start_date: "2026-07-01",
      },
    } as GameStateData;

    mockedInvoke.mockResolvedValueOnce([]).mockResolvedValueOnce({
      action: "advanced",
      game: advancedGame,
      results: [],
    });

    render(<HookHarness hasMatchToday={false} defaultMatchMode="live" />);

    fireEvent.click(screen.getByRole("button", { name: "Continue" }));

    await waitFor((): void => {
      expect(mockedInvoke).toHaveBeenNthCalledWith(1, "check_blocking_actions");
      expect(mockedInvoke).toHaveBeenNthCalledWith(2, "advance_time_with_mode", {
        careerToken: 0,
        mode: "live",
      });
    });

    expect(navigateMock).not.toHaveBeenCalled();
  });

  it("checks blocking actions before skipping to match day and stops when blockers exist", async (): Promise<void> => {
    mockedInvoke.mockResolvedValueOnce([
      {
        id: "contract_wage_risk",
        severity: "warn",
        tab: "Finances",
        text_key: "notifications.blockers.contractWageRisk",
        text_params: { amount: "€1M" },
      },
    ]);

    render(<HookHarness hasMatchToday={false} defaultMatchMode="live" />);

    fireEvent.click(screen.getByRole("button", { name: "Skip" }));

    await waitFor((): void => {
      expect(mockedInvoke).toHaveBeenCalledWith("check_blocking_actions");
      expect(screen.getByTestId("blocker-count")).toHaveTextContent("1");
    });

    expect(mockedInvoke).toHaveBeenCalledTimes(1);
  });

  it("fires a single backend skip when Skip is double-clicked", async (): Promise<void> => {
    // Regression: the re-entrancy guard is a ref, not `isAdvancing` — two
    // rapid clicks both read the stale pre-commit state, so without the ref
    // two concurrent skip_to_match_day calls raced to setGameState.
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "check_blocking_actions") return [];
      if (command === "skip_to_match_day") {
        return {
          action: "arrived",
          date: "2026-07-05",
          days_skipped: 3,
          reached_match_day: true,
          results: [],
          game: { clock: { current_date: "2026-07-05T00:00:00Z" } },
        };
      }
      throw new Error(`unexpected command ${command}`);
    });

    render(<HookHarness hasMatchToday={false} defaultMatchMode="live" />);

    const skip = screen.getByRole("button", { name: "Skip" });
    fireEvent.click(skip);
    fireEvent.click(skip);

    await waitFor((): void => {
      expect(
        mockedInvoke.mock.calls.filter(([command]) => command === "skip_to_match_day"),
      ).toHaveLength(1);
    });
  });

  // Given a weekly auto-save that could not be written
  // When the Continue button advances without the digest
  // Then the screen is handed the auto-save error once (#1181 review)
  it("passes a Continue's auto-save failure on to the screen", async (): Promise<void> => {
    const onAutoSaveFailed = vi.fn();
    mockedInvoke.mockResolvedValueOnce([]).mockResolvedValueOnce({
      action: "advanced",
      game: { clock: { current_date: "2026-07-06", start_date: "2026-07-01" } },
      results: [],
      auto_save_error: "be.error.autoSave.failed",
    });

    render(
      <HookHarness
        hasMatchToday={false}
        defaultMatchMode="live"
        onAutoSaveFailed={onAutoSaveFailed}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "Continue" }));

    await waitFor((): void => {
      expect(onAutoSaveFailed).toHaveBeenCalledWith("be.error.autoSave.failed");
    });
    expect(onAutoSaveFailed).toHaveBeenCalledTimes(1);
  });

  // Given the same
  // When the skip to the next match day crosses the week
  // Then the screen is handed the auto-save error once
  it("passes a skip's auto-save failure on to the screen", async (): Promise<void> => {
    const onAutoSaveFailed = vi.fn();
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "check_blocking_actions") return [];
      if (command === "skip_to_match_day") {
        return {
          action: "arrived",
          date: "2026-07-07",
          days_skipped: 6,
          reached_match_day: true,
          results: [],
          game: { clock: { current_date: "2026-07-07T00:00:00Z" } },
          auto_save_error: "be.error.autoSave.failed",
        };
      }
      throw new Error(`unexpected command ${command}`);
    });

    render(
      <HookHarness
        hasMatchToday={false}
        defaultMatchMode="live"
        onAutoSaveFailed={onAutoSaveFailed}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "Skip" }));

    await waitFor((): void => {
      expect(onAutoSaveFailed).toHaveBeenCalledWith("be.error.autoSave.failed");
    });
    expect(onAutoSaveFailed).toHaveBeenCalledTimes(1);
  });

  describe("while the backend holds a match in progress", (): void => {
    const MATCH_IN_PROGRESS = "be.error.liveMatch.inProgress";

    /**
     * Given match day on the dashboard, and a backend that still holds the match (the match
     *       screen was left without finishing it), so it refuses to advance
     * When the manager confirms the match
     * Then they are taken to the match screen, which picks the match up where it stands: the
     *      refusal tells them to finish the match, and this is the only way to it.
     */
    it("takes the manager back to the match when the confirmed match is refused", async (): Promise<void> => {
      mockedInvoke.mockRejectedValueOnce(MATCH_IN_PROGRESS);
      render(<HookHarness hasMatchToday defaultMatchMode="live" />);

      fireEvent.click(screen.getByRole("button", { name: "Continue" }));
      fireEvent.click(screen.getByRole("button", { name: "Confirm Match" }));

      await waitFor((): void => {
        expect(navigateMock).toHaveBeenCalledWith("/match");
      });
      expect(navigateMock).toHaveBeenCalledTimes(1);
    });

    /**
     * Given the same backend
     * When the manager skips to the next match day
     * Then they are taken to the match screen the same way.
     */
    it("takes the manager back to the match when a skip is refused", async (): Promise<void> => {
      mockedInvoke.mockImplementation((command: string) => {
        if (command === "check_blocking_actions") return Promise.resolve([]);
        if (command === "skip_to_match_day") return Promise.reject(MATCH_IN_PROGRESS);
        return Promise.reject(new Error(`unexpected command ${command}`));
      });
      render(<HookHarness hasMatchToday={false} defaultMatchMode="live" />);

      fireEvent.click(screen.getByRole("button", { name: "Skip" }));

      await waitFor((): void => {
        expect(navigateMock).toHaveBeenCalledWith("/match");
      });
      expect(navigateMock).toHaveBeenCalledTimes(1);
    });

    /**
     * Given the "Continue skips to the next event" setting on, a day with no match of the
     *       manager's own, and a backend that still holds a match, so it refuses to advance
     * When the manager presses Continue, which runs the day-by-day digest
     * Then they are taken to the match screen as on the other two ways to advance, and the digest
     *      does not stop on an error it gives no way out of.
     */
    it("takes the manager back to the match when the day-by-day digest is refused", async (): Promise<void> => {
      const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
      mockedInvoke.mockImplementation((command: string) => {
        if (command === "check_blocking_actions") return Promise.resolve([]);
        if (command === "advance_one_day") return Promise.reject(MATCH_IN_PROGRESS);
        return Promise.reject(new Error(`unexpected command ${command}`));
      });
      render(<HookHarness hasMatchToday={false} defaultMatchMode="live" continueToNextEvent />);

      fireEvent.click(screen.getByRole("button", { name: "Continue" }));

      await waitFor((): void => {
        expect(navigateMock).toHaveBeenCalledWith("/match");
      });
      expect(navigateMock).toHaveBeenCalledTimes(1);
      expect(screen.getByTestId("digest-stop")).toHaveTextContent("none");
      consoleError.mockRestore();
    });

    /**
     * Given the same setting, and a backend that refuses the day for another reason
     * When the manager presses Continue
     * Then they stay on the dashboard and the digest stops on its error, as before.
     */
    it("stops the digest on its error when the day fails for another reason", async (): Promise<void> => {
      const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
      mockedInvoke.mockImplementation((command: string) => {
        if (command === "check_blocking_actions") return Promise.resolve([]);
        if (command === "advance_one_day") return Promise.reject("be.error.careerChanged");
        return Promise.reject(new Error(`unexpected command ${command}`));
      });
      render(<HookHarness hasMatchToday={false} defaultMatchMode="live" continueToNextEvent />);

      fireEvent.click(screen.getByRole("button", { name: "Continue" }));

      await waitFor((): void => {
        expect(screen.getByTestId("digest-stop")).toHaveTextContent("error");
      });
      expect(navigateMock).not.toHaveBeenCalled();
      consoleError.mockRestore();
    });

    /**
     * Given a backend that refuses the advance for another reason (the career was replaced)
     * When the manager confirms the match
     * Then they stay on the dashboard: only a match in progress has a match screen to go to.
     */
    it("stays on the dashboard when the advance fails for another reason", async (): Promise<void> => {
      const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
      mockedInvoke.mockRejectedValueOnce("be.error.careerChanged");
      render(<HookHarness hasMatchToday defaultMatchMode="live" />);

      fireEvent.click(screen.getByRole("button", { name: "Continue" }));
      fireEvent.click(screen.getByRole("button", { name: "Confirm Match" }));

      await waitFor((): void => {
        expect(consoleError).toHaveBeenCalledWith(
          "Failed to advance time:",
          "be.error.careerChanged",
        );
      });
      expect(navigateMock).not.toHaveBeenCalled();
      consoleError.mockRestore();
    });
  });
});
