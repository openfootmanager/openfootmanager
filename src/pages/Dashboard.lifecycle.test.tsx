import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import type { DashboardTabContentModel } from "../components/dashboard/dashboardTabContentModel";
import { resetFamiliarityCache } from "../hooks/useFamiliarity";
import { resetTacticsLineupCache } from "../hooks/useTacticsLineupProjection";
import i18n, { i18nReady } from "../i18n";
import { useGameStore } from "../store/gameStore";
import { useSettingsStore } from "../store/settingsStore";
import Dashboard from "./Dashboard";
import { createBackendFinanceSnapshot, createGameState } from "./Dashboard.testFixtures";

const navigate = vi.fn();
const invoke = vi.fn();
const listeners = new Map<string, () => Promise<void>>();

vi.mock("react-router-dom", () => ({ useNavigate: () => navigate }));
vi.mock("../context/ThemeContext", () => ({
  useTheme: () => ({ isDark: false, toggleTheme: vi.fn() }),
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invoke(...args),
  isTauri: () => false,
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (event: string, handler: () => Promise<void>) => {
    listeners.set(event, handler);
    return () => {
      if (listeners.get(event) === handler) listeners.delete(event);
    };
  },
}));
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({ onCloseRequested: async () => () => {} }),
}));

// Keep the real stores and controls. Individual tabs make their own unrelated requests.
vi.mock("../components/dashboard/DashboardTabContent", () => ({
  default: ({ viewModel }: { viewModel: DashboardTabContentModel }) => (
    <output aria-label="Visited pages">{[...viewModel.visitedOnboardingTabs].join(", ")}</output>
  ),
}));

let game = createGameState();
let answers: Record<string, () => unknown>;

beforeEach(async () => {
  await i18nReady;
  await i18n.changeLanguage("en");
  resetTacticsLineupCache();
  resetFamiliarityCache();
  listeners.clear();
  navigate.mockClear();
  game = { ...createGameState(), career_token: 17 };
  useGameStore.getState().clearGame();
  useGameStore.getState().setGameActive(true, "Jane Doe");
  useGameStore.getState().setGameState(game);
  useSettingsStore.setState({ loaded: true });
  answers = {
    get_active_game: () => game,
    get_active_save_id: () => "first",
    get_career_stage: () => "employed",
    get_finance_snapshot: () => ({ snapshot: createBackendFinanceSnapshot() }),
    get_settings: () => ({ settings: {}, supported_currencies: [] }),
  };
  invoke.mockReset().mockImplementation(async (command: string) => answers[command]?.() ?? null);
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.useRealTimers();
});

async function openDashboard(initialTab = "Home") {
  const page = render(<Dashboard initialTab={initialTab} />);
  // Let the active game and save id settle before simulating the next event.
  await act(async () => {
    await Promise.resolve();
  });
  return page;
}

async function refresh() {
  const handler = listeners.get("game-state-changed");
  if (!handler) throw new Error("Missing game change listener");
  await act(handler);
}

function button(name: string | RegExp) {
  return screen.getByRole("button", { name });
}

/** Given a loaded club and cold settings and caches, when Home opens, then each request runs in order. */
it("asks for the club and career once in mount order", async () => {
  useSettingsStore.setState({ loaded: false });
  await openDashboard();
  expect(invoke.mock.calls.map(([command]) => command)).toEqual([
    "get_tactics_lineup",
    "get_familiarity",
    "get_settings",
    "get_squad_fitness",
    "get_manager_standing",
    "get_board_expectation",
    "get_finance_snapshot",
    "get_active_game",
    "get_active_save_id",
    "get_club_league_standing",
    "get_career_stage",
  ]);
});

/** Given no active career, when the page mounts, then it leaves without fetching a game. */
it("returns to the menu without asking for an inactive game", async () => {
  useGameStore.getState().clearGame();
  await openDashboard();
  expect(navigate).toHaveBeenCalledWith("/");
  expect(invoke.mock.calls.map(([command]) => command)).not.toContain("get_active_game");
  expect(useGameStore.getState().gameState).toBeNull();
});

/** Given a failed initial request, when a refresh succeeds, then the career can still load. */
it("recovers from a failed first load on the next game change", async () => {
  useGameStore.setState({ gameState: null, sessionState: null });
  answers.get_active_game = () => Promise.reject(new Error("unavailable"));
  await openDashboard();
  expect(screen.getByRole("status")).toHaveTextContent(i18n.t("dashboard.loading"));
  expect(navigate).not.toHaveBeenCalled();
  answers.get_active_game = () => game;
  await refresh();
  expect(screen.getByRole("heading", { name: "Home" })).toBeInTheDocument();
  expect(useGameStore.getState().gameState).toEqual(game);
});

/** Given a loaded game, when the backend loses it, then a refresh clears the store and leaves. */
it("clears the career and returns to the menu when refresh fails", async () => {
  await openDashboard();
  expect(useGameStore.getState().hasActiveGame).toBe(true);
  answers.get_active_game = () => Promise.reject(new Error("no active career"));
  await refresh();
  expect(useGameStore.getState().hasActiveGame).toBe(false);
  expect(useGameStore.getState().gameState).toBeNull();
  expect(navigate).toHaveBeenCalledWith("/");
});

/** Given an active subscription, when the page closes, then later changes cannot refresh it. */
it("stops listening for game changes on unmount", async () => {
  const page = await openDashboard();
  expect(listeners.has("game-state-changed")).toBe(true);
  page.unmount();
  await Promise.resolve();
  expect(listeners.has("game-state-changed")).toBe(false);
});

/** Given the dashboard, when Settings opens, then it knows where to return. */
it("opens Settings with the dashboard as its return route", async () => {
  await openDashboard();
  fireEvent.click(button(i18n.t("dashboard.settings")));
  expect(navigate).toHaveBeenCalledWith("/settings", { state: { from: "/dashboard" } });
});
