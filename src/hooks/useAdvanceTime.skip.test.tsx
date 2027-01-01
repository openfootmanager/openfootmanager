import { act, fireEvent, render, screen } from "@testing-library/react";
import type { JSX } from "react";
import { useTranslation } from "react-i18next";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";

import { dashboardAdvanceControls } from "../components/dashboard/dashboardAdvanceControls";
import DashboardOverlays from "../components/dashboard/DashboardOverlays";
import i18n, { i18nReady } from "../i18n";
import type { SkipToMatchDayResponse } from "../services/advanceTimeService";
import { type GameStateData, useGameStore } from "../store/gameStore";
import type { TimeBlocker } from "../store/generated/TimeBlocker";
import { useAdvanceTime } from "./useAdvanceTime";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("react-router-dom", () => ({ useNavigate: () => vi.fn() }));

// jsdom has no scrollIntoView; the digest scrolls to its newest day.
Element.prototype.scrollIntoView = vi.fn();

const mockedInvoke = vi.mocked(invoke);

/** The dashboard as far as a skip goes: the header's button, and the overlays it opens. */
function Dashboard(): JSX.Element {
  const { t } = useTranslation();
  const setGameState = useGameStore((state) => state.setGameState);
  const advance = useAdvanceTime(setGameState, false, "live", true, false);
  const controls = dashboardAdvanceControls(advance, t);
  return (
    <main>
      <button type="button" onClick={() => void controls.header.onSkipToMatchDay()}>
        Skip from the header
      </button>
      <DashboardOverlays
        {...controls.overlays}
        handleCloseQuit={vi.fn()}
        handleExitToMenu={vi.fn()}
        handleNavigate={vi.fn()}
        isExitingToMenu={false}
        setShowCloseConfirm={vi.fn()}
        setShowExitConfirm={vi.fn()}
        showCloseConfirm={false}
        showExitConfirm={false}
        teams={[]}
        todayMatchFixture={null}
      />
    </main>
  );
}

function gameOn(day: string): GameStateData {
  return {
    clock: { current_date: day, start_date: "2026-01-01" },
    manager: { id: "manager-1", nationality: "GB", team_id: "team-1", career_history: [] },
    teams: [],
    players: [],
    staff: [],
    news: [],
    messages: [],
    league: null,
  } as unknown as GameStateData;
}

/** What the backend sends for a skip that stopped on `day`, on a match or out of days. */
function stoppedOn(day: string, daysSkipped: number, isMatchDay: boolean): SkipToMatchDayResponse {
  return {
    action: "arrived",
    date: day,
    days_skipped: daysSkipped,
    reached_match_day: isMatchDay,
    game: gameOn(day),
    results: [],
  };
}

function openDashboard(
  skips: SkipToMatchDayResponse[],
  { blockerChecks = [], click = true }: { blockerChecks?: TimeBlocker[][]; click?: boolean } = {},
): void {
  mockedInvoke.mockImplementation(async (command: string) => {
    if (command === "check_blocking_actions") return blockerChecks.shift() ?? [];
    if (command === "skip_to_match_day") return skips.shift();
    throw new Error(`unexpected command ${command}`);
  });
  useGameStore.getState().setGameState(gameOn("2026-06-01"));
  render(<Dashboard />);
  if (click) fireEvent.click(screen.getByRole("button", { name: "Skip from the header" }));
}

/** Leaves every blocker check after the next one unanswered until the returned function is called. */
function holdEveryCheckButTheNext(): () => void {
  const answers = mockedInvoke.getMockImplementation();
  let release = (): void => {};
  const held = new Promise<void>((resolve) => {
    release = resolve;
  });
  let checks = 0;
  mockedInvoke.mockImplementation(async (...call) => {
    if (call[0] === "check_blocking_actions" && ++checks > 1) await held;
    return answers?.(...call);
  });
  return release;
}

function skipsStarted(): number {
  return mockedInvoke.mock.calls.filter(([command]) => command === "skip_to_match_day").length;
}

const SIXTY_DAYS = "Days passed without a match: 60";
const MATCH_DAY = "Your fixture is ready to play.";

function skipOnButton(): HTMLElement {
  return screen.getByRole("button", { name: "Skip to Match Day" });
}

describe("what the screen says when a skip to the match day stops", (): void => {
  beforeEach(async (): Promise<void> => {
    await i18nReady;
    await i18n.changeLanguage("en");
    mockedInvoke.mockReset();
    useGameStore.getState().clearGame();
  });

  /**
   * Given the next match more than 60 days away
   * When he skips to the match day
   * Then the screen says that 60 days passed without a match, and he can skip on to it
   */
  it("says that the days passed without a match, and skips on", async (): Promise<void> => {
    openDashboard([stoppedOn("2026-07-31", 60, false), stoppedOn("2026-08-05", 5, true)]);

    expect(await screen.findByText(SIXTY_DAYS)).toBeInTheDocument();
    expect(screen.queryByText(MATCH_DAY)).not.toBeInTheDocument();

    fireEvent.click(skipOnButton());

    expect(await screen.findByText(MATCH_DAY)).toBeInTheDocument();
    expect(screen.queryByText(SIXTY_DAYS)).not.toBeInTheDocument();
  });

  /**
   * Given a match within 60 days
   * When he skips to the match day
   * Then the screen says that it is match day
   */
  it("says that it is match day when it reached one", async (): Promise<void> => {
    openDashboard([stoppedOn("2026-06-08", 7, true)]);

    expect(await screen.findByText(MATCH_DAY)).toBeInTheDocument();
    expect(screen.queryByText(/without a match/)).not.toBeInTheDocument();
  });

  /**
   * Given a skip that ended without a match, and a starter injured on its last day
   * When he skips on
   * Then the injury stops him first, and no day passes until he says to go on
   */
  it("asks about a blocker of the last day before it skips on", async (): Promise<void> => {
    const injuredStarter: TimeBlocker = {
      id: "injured_xi",
      severity: "warn",
      tab: "Squad",
      text_key: "notifications.blockers.injuredXi",
      text_params: { count: "1", players: "Barbosa" },
    };
    openDashboard([stoppedOn("2026-07-31", 60, false), stoppedOn("2026-08-05", 5, true)], {
      blockerChecks: [[], [injuredStarter]],
    });
    await screen.findByText(SIXTY_DAYS);

    fireEvent.click(skipOnButton());

    const goOn = await screen.findByRole("button", { name: "Continue Anyway" });
    expect(skipsStarted()).toBe(1);

    fireEvent.click(goOn);

    expect(await screen.findByText(MATCH_DAY)).toBeInTheDocument();
  });

  /**
   * Given a skip that ended without a match
   * When he clicks to skip on twice, and the second click's check is answered after the first
   *      click's skip has landed on his match day
   * Then the skip stays on that day: the second click starts nothing
   */
  it("skips on once for a double click", async (): Promise<void> => {
    openDashboard([stoppedOn("2026-07-31", 60, false), stoppedOn("2026-08-05", 5, true)]);
    await screen.findByText(SIXTY_DAYS);
    const answerLateChecks = holdEveryCheckButTheNext();

    const button = skipOnButton();
    fireEvent.click(button);
    fireEvent.click(button);
    await screen.findByText(MATCH_DAY);
    await act(async () => answerLateChecks());

    expect(skipsStarted()).toBe(2);
    expect(screen.getByText(MATCH_DAY)).toBeInTheDocument();
  });

  /**
   * Given a manager on the dashboard
   * When he clicks the header's skip twice, and the second click's check is answered after the
   *      first click's skip has landed on his match day
   * Then only one skip runs
   */
  it("skips once for a double click in the header", async (): Promise<void> => {
    openDashboard([stoppedOn("2026-06-08", 7, true), stoppedOn("2026-06-15", 7, true)], {
      click: false,
    });
    const answerLateChecks = holdEveryCheckButTheNext();

    const button = screen.getByRole("button", { name: "Skip from the header" });
    fireEvent.click(button);
    fireEvent.click(button);
    await screen.findByText(MATCH_DAY);
    await act(async () => answerLateChecks());

    expect(skipsStarted()).toBe(1);
  });

  /**
   * Given the digest of a skip that met no match, still open
   * When an agent loads another career
   * Then the digest and its way to skip on are gone: they would advance the new career
   */
  it("closes when another career is loaded", async (): Promise<void> => {
    openDashboard([stoppedOn("2026-07-31", 60, false)]);
    expect(await screen.findByText(SIXTY_DAYS)).toBeInTheDocument();

    act(() => useGameStore.getState().setGameState({ ...gameOn("2031-01-10"), career_token: 9 }));

    expect(screen.queryByText(SIXTY_DAYS)).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Skip to Match Day" })).not.toBeInTheDocument();
  });
});
