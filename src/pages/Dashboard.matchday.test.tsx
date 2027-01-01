import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import i18n, { i18nReady } from "../i18n";
import type { FixtureData, LeagueData } from "../store/types";
import Dashboard from "./Dashboard";
import { createGameState, foreignLeagueStillPlaying } from "./Dashboard.testFixtures";

// The stores hand out the same functions on every render, as the real ones do: an effect that
// depends on one must not run again for nothing.
const actions = vi.hoisted(() => ({
  setGameState: vi.fn(),
  announceSacking: vi.fn(),
  clearGame: vi.fn(),
  markClean: vi.fn(),
  loadSettings: vi.fn(),
  updateSettings: vi.fn(),
  navigate: vi.fn(),
}));

// jsdom has no scrollIntoView; the digest of an advanced day scrolls its feed.
Element.prototype.scrollIntoView = vi.fn();

const invokeMock = vi.fn();
let gameState = createGameState();
let settings = {};

vi.mock("react-router-dom", () => ({
  useNavigate: () => actions.navigate,
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({ onCloseRequested: () => Promise.resolve(() => {}) }),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: () => Promise.resolve(() => {}),
}));

vi.mock("../store/gameStore", () => {
  const getState = () => ({
    hasActiveGame: true,
    gameState,
    isDirty: false,
    ...actions,
  });
  type State = ReturnType<typeof getState>;
  const useGameStore = (select?: (state: State) => unknown) =>
    select ? select(getState()) : getState();
  return { useGameStore: Object.assign(useGameStore, { getState }) };
});

vi.mock("../store/settingsStore", () => {
  const getState = () => ({
    settings,
    currency: { code: "EUR", symbol: "€", exchange_rate: 1 },
    supportedCurrencies: { EUR: { code: "EUR", symbol: "€", exchange_rate: 1 } },
    loaded: true,
    ...actions,
  });
  return { useSettingsStore: Object.assign(getState, { getState }) };
});

vi.mock("../components/dashboard/DashboardSidebar", () => ({ default: () => null }));
vi.mock("../components/dashboard/DashboardAlerts", () => ({ default: () => null }));
vi.mock("../components/dashboard/DashboardTabContent", () => ({ default: () => null }));
vi.mock("../components/dashboard/DashboardHeader", () => ({
  default: ({ onContinue }: { onContinue: () => void }) => (
    <button type="button" onClick={() => onContinue()}>
      press-continue
    </button>
  ),
}));

/** The user's division, with a match of theirs on the day the game stands on. */
function divisionWithTodaysMatch(): LeagueData {
  const match = {
    id: "eng-1",
    competition_id: "eng-d2",
    competition: "League",
    competitive: true,
    advancing_team_id: null,
    matchday: 1,
    date: "2026-07-10",
    home_team_id: "team-1",
    away_team_id: "team-2",
    status: "Scheduled",
    result: null,
  } as FixtureData;
  return {
    ...foreignLeagueStillPlaying(),
    id: "eng-d2",
    name: "Second Division",
    country_id: "ENG",
    participant_ids: ["team-1", "team-2"],
    fixtures: [match],
  };
}

function commandsSent(): unknown[] {
  return invokeMock.mock.calls.map(([command]) => command);
}

describe("Dashboard on the day of the user's match", () => {
  beforeEach(async () => {
    await i18nReady;
    await i18n.changeLanguage("en");
    invokeMock.mockReset();
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "get_active_game") return gameState;
      if (command === "check_blocking_actions") return [];
      if (command === "get_unread_mail") return { unread: 0, urgent: 0 };
      // What the backend answers on a match day, whatever the career follows: nothing was played.
      if (command === "advance_one_day") {
        return { action: "match_day", game: gameState, date: "2026-07-10", results: [] };
      }
      return null;
    });
    gameState = createGameState();
    gameState.competitions = [foreignLeagueStillPlaying(), divisionWithTodaysMatch()];
    gameState.followed_competition_ids = ["ar-d1-apertura"];
  });

  /**
   * Given a manager in England whose career follows only an Argentine league, and a match today
   * When they press Continue, with either way of continuing chosen in the settings
   * Then they are asked about the match: it is neither skipped nor delegated without a word.
   */
  it.each([
    { continueTo: "the next event", continue_to_next_event: true, default_match_mode: "live" },
    { continueTo: "the next day", continue_to_next_event: false, default_match_mode: "delegate" },
  ])(
    "asks before a match the career does not follow, continuing to $continueTo",
    async (chosen) => {
      settings = { language: "en", sidebar_collapsed: false, ...chosen };
      render(<Dashboard />);
      fireEvent.click(await screen.findByRole("button", { name: "press-continue" }));

      const dialog = await screen.findByRole("dialog", { name: "Match Day" });

      expect(dialog).toHaveTextContent("Alpha FC vs Beta FC");
      expect(commandsSent()).not.toContain("advance_one_day");
      expect(commandsSent()).not.toContain("advance_time_with_mode");
    },
  );

  /**
   * Given the same day, and the match confirmation open
   * When the manager confirms
   * Then the day is advanced in the mode they chose, and the game that comes back is shown.
   */
  it("plays the confirmed match in the chosen mode", async () => {
    const nextDay = createGameState();
    nextDay.clock = { ...nextDay.clock, current_date: "2026-07-11T12:00:00Z" };
    const beforeTheMatch = invokeMock.getMockImplementation();
    invokeMock.mockImplementation(async (command: string) =>
      command === "advance_time_with_mode"
        ? { action: "advanced", mode: "delegate", game: nextDay, results: [] }
        : beforeTheMatch?.(command),
    );
    settings = { language: "en", default_match_mode: "delegate", continue_to_next_event: true };
    render(<Dashboard />);
    fireEvent.click(await screen.findByRole("button", { name: "press-continue" }));
    fireEvent.click(await screen.findByRole("button", { name: "Confirm" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith(
        "advance_time_with_mode",
        expect.objectContaining({ mode: "delegate" }),
      ),
    );
    await waitFor(() => expect(actions.setGameState).toHaveBeenCalledWith(nextDay));
  });
});
