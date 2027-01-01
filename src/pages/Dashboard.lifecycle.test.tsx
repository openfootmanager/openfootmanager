import { Activity } from "react";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import type { DashboardTabContentModel } from "../components/dashboard/dashboardTabContentModel";
import { resetFamiliarityCache } from "../hooks/useFamiliarity";
import i18n, { i18nReady } from "../i18n";
import { useGameStore } from "../store/gameStore";
import type { TimeBlocker } from "../store/generated/TimeBlocker";
import { useSettingsStore } from "../store/settingsStore";
import { createSquadFitness } from "../test-utils/factories";
import Dashboard from "./Dashboard";
import * as portraits from "../services/portraitService";
import {
  createBackendFinanceSnapshot,
  createGameState,
  foreignLeagueStillPlaying,
  installRecordingStorage,
} from "./Dashboard.testFixtures";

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
type CloseHandler = (event: { preventDefault: () => void }) => Promise<void>;
const closeHandlers = new Set<CloseHandler>();
const destroy = vi.fn();
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    onCloseRequested: async (handler: CloseHandler) => {
      closeHandlers.add(handler);
      return () => closeHandlers.delete(handler);
    },
    destroy,
  }),
}));

// Keep the real stores and controls. Individual tabs make their own unrelated requests.
vi.mock("../components/dashboard/DashboardTabContent", () => ({
  default: ({ viewModel }: { viewModel: DashboardTabContentModel }) => (
    <output aria-label="Visited pages">{[...viewModel.visitedOnboardingTabs].join(", ")}</output>
  ),
}));

vi.mock("../components/teamProfile", () => ({
  default: ({ onSelectPlayer }: { onSelectPlayer: (id: string) => void }) => (
    <button type="button" onClick={() => onSelectPlayer("player-1")}>
      Open striker
    </button>
  ),
}));
vi.mock("../components/playerProfile/PlayerProfile", () => ({ default: () => null }));

let game = createGameState();
let answers: Record<string, () => unknown>;

beforeEach(async () => {
  await i18nReady;
  await i18n.changeLanguage("en");
  resetFamiliarityCache();
  listeners.clear();
  closeHandlers.clear();
  destroy.mockClear();
  navigate.mockClear();
  game = { ...createGameState(), career_token: 17 };
  useGameStore.getState().clearGame();
  useGameStore.getState().setGameActive(true);
  useGameStore.getState().setGameState(game);
  useSettingsStore.setState({ loaded: true });
  answers = {
    check_blocking_actions: () => [],
    get_active_game: () => game,
    get_active_save_id: () => "first",
    get_career_stage: () => "employed",
    get_finance_snapshot: () => ({ snapshot: createBackendFinanceSnapshot() }),
    get_settings: () => ({ settings: {}, supported_currencies: [] }),
    get_unread_mail: () => ({ unread: 0, urgent: 0 }),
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

function startRefresh() {
  const handler = listeners.get("game-state-changed");
  if (!handler) throw new Error("Missing game change listener");
  return handler();
}

async function refresh() {
  await act(startRefresh);
}

function button(name: string | RegExp) {
  return screen.getByRole("button", { name });
}

/** Given a loaded club and cold settings and caches, when Home opens, then each request runs in order. */
it("asks for the club and career once in mount order", async () => {
  useSettingsStore.setState({ loaded: false });
  await openDashboard();
  expect(invoke.mock.calls.map(([command]) => command)).toEqual([
    "get_familiarity",
    "get_settings",
    "get_squad_fitness",
    "get_manager_standing",
    "get_board_expectation",
    "get_finance_snapshot",
    "check_blocking_actions",
    "get_unread_mail",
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

async function openUnreadableCareer() {
  useGameStore.setState({ gameState: null, sessionState: null, isDirty: false });
  answers.get_active_game = () => Promise.reject("be.error.noActiveGameSession");
  await openDashboard();
}

/** Given no snapshot, when the first read fails, then focus lands on the translated alert. */
it("announces the first load failure and offers both ways out", async () => {
  await openUnreadableCareer();
  const alert = screen.getByRole("alert");
  expect(screen.getByRole("heading", { name: "Something went wrong" })).toBeVisible();
  expect(alert).toHaveTextContent("No active game session");
  expect(alert).toHaveFocus();
  expect(button("Try again")).toBeEnabled();
  expect(button("Back to main menu")).toBeEnabled();
  expect(navigate).not.toHaveBeenCalled();
});

/** Given a failed load, when the retry fails differently, then its reason replaces the first. */
it("shows the new error after a failed retry", async () => {
  await openUnreadableCareer();
  answers.get_active_game = () => Promise.reject(new Error("storage offline"));
  fireEvent.click(button("Try again"));
  const alert = await screen.findByRole("alert");
  expect(alert).toHaveTextContent("storage offline");
  expect(alert).not.toHaveTextContent("No active game session");
  await waitFor(() => expect(alert).toHaveFocus());
});

/** Given a failed load, when the retry succeeds, then the dashboard replaces the alert. */
it("opens the career on retry", async () => {
  await openUnreadableCareer();
  answers.get_active_game = () => game;
  fireEvent.click(button("Try again"));
  expect(await screen.findByRole("heading", { name: "Home" })).toBeVisible();
  expect(screen.queryByRole("alert")).toBeNull();
});

/** Given a failed load, when leaving, then the backend closes the game before the menu opens. */
it("closes the unreadable career before returning to the menu", async () => {
  const exit = pending<void>();
  answers.exit_to_menu = () => exit.promise;
  await openUnreadableCareer();
  fireEvent.click(button("Back to main menu"));
  expect(invoke).toHaveBeenCalledWith("exit_to_menu");
  expect(navigate).not.toHaveBeenCalled();
  expect(useGameStore.getState().hasActiveGame).toBe(true);
  await act(async () => exit.resolve());
  expect(useGameStore.getState().hasActiveGame).toBe(false);
  expect(useGameStore.getState().gameState).toBeNull();
  expect(navigate).toHaveBeenCalledWith("/");
});

/** Given an unreadable career, when exit fails, then the reason and recovery actions remain. */
it("keeps the recovery screen open if the career cannot close", async () => {
  answers.exit_to_menu = () => Promise.reject(new Error("disk full"));
  await openUnreadableCareer();
  fireEvent.click(button("Back to main menu"));
  expect(await screen.findByRole("alert")).toHaveTextContent("disk full");
  expect(button("Back to main menu")).toBeEnabled();
  expect(button("Try again")).toBeEnabled();
  expect(useGameStore.getState().hasActiveGame).toBe(true);
  expect(navigate).not.toHaveBeenCalled();
});

/** Given a failed initial request, when a refresh succeeds, then the career can still load. */
it("recovers from a failed first load on the next game change", async () => {
  await openUnreadableCareer();
  expect(screen.getByRole("alert")).toHaveTextContent("No active game session");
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

/** Given an open career, when another replaces it, then the sidebar shows its manager's display name. */
it("shows the new manager's display name after an external career switch", async () => {
  await openDashboard();
  expect(button("Manager")).toHaveAccessibleDescription(/^Jane Doe Alpha FC/);
  game = {
    ...game,
    career_token: 18,
    manager: {
      ...game.manager,
      first_name: "Ana",
      last_name: "Silva",
      known_as: "Nina",
      display_name: "Nina",
    },
  };
  await refresh();
  expect(button("Manager")).toHaveAccessibleDescription(/^Nina Alpha FC/);
});

/** Given a slow first load, when another career opens first, then visits use the new save id. */
it("keeps the second career's save id when the first load finishes last", async () => {
  const storage = installRecordingStorage();
  try {
    const firstId = pending<string>();
    answers.get_active_save_id = () => firstId.promise;
    await openDashboard();
    expect(invoke).toHaveBeenCalledWith("get_active_save_id");
    game = { ...game, career_token: 18 };
    answers.get_active_save_id = () => "second";
    await refresh();
    expect(useGameStore.getState().gameState?.career_token).toBe(18);

    await act(async () => firstId.resolve("first"));
    fireEvent.click(button("Squad"));
    const prefix = "ofm-onboarding-visited-tabs:save:";
    expect(window.localStorage.getItem(`${prefix}second`)).toBe('["Squad"]');
    expect(window.localStorage.getItem(`${prefix}first`)).toBeNull();
  } finally {
    storage.restore();
  }
});

/** Given a pending retry, when a refresh wins, then the retry cannot replace package text or route. */
it("ignores a late retry after a new career opens", async () => {
  await openUnreadableCareer();
  const retry = pending<typeof game>();
  answers.get_active_game = () => retry.promise;
  fireEvent.click(button("Try again"));
  expect(screen.getByRole("status")).toHaveTextContent(i18n.t("dashboard.loading"));
  const first = game;
  game = {
    ...game,
    career_token: 18,
    extra_translations: { en: { tournaments: { customCup: "Second Cup" } } },
  };
  answers.get_active_game = () => game;
  await refresh();
  expect(screen.getByRole("heading", { name: "Home" })).toBeVisible();
  answers.get_career_stage = () => "awaitingClub";
  await act(async () => retry.resolve(first));
  expect(i18n.getResource("en", "pkgTranslations", "tournaments.customCup")).toBe("Second Cup");
  expect(navigate).not.toHaveBeenCalled();
});

/** Given two refreshes at the same revision, when the older one finishes last, then it changes nothing. */
it("ignores an older refresh even when the store would accept its revision", async () => {
  await openDashboard();
  const old = pending<typeof game>();
  answers.get_active_game = () => old.promise;
  const earlier = startRefresh();
  answers.get_active_game = () => game;
  await refresh();
  act(() => useGameStore.getState().markClean());
  await act(async () => {
    old.resolve({ ...game });
    await earlier;
  });
  expect(useGameStore.getState().isDirty).toBe(false);
});

/** Given a slow refresh, when it fails after a newer success, then the new game stays open. */
it("ignores a superseded refresh failure", async () => {
  await openDashboard();
  const old = pending<void>();
  answers.get_active_game = async () => {
    await old.promise;
    throw new Error("offline");
  };
  const earlier = startRefresh();
  game = { ...game, career_token: 18 };
  answers.get_active_game = () => game;
  await refresh();
  await act(async () => {
    old.resolve();
    await earlier;
  });
  expect(useGameStore.getState().gameState?.career_token).toBe(18);
  expect(navigate).not.toHaveBeenCalled();
});

/** Given a pending stage check, when a newer load starts, then the old route cannot redirect it. */
it("ignores a late team selection route", async () => {
  const stage = pending<string>();
  answers.get_career_stage = () => stage.promise;
  await openDashboard();
  expect(invoke).toHaveBeenCalledWith("get_career_stage");
  game = { ...game, career_token: 18 };
  answers.get_career_stage = () => "employed";
  await refresh();
  await act(async () => stage.resolve("awaitingClub"));
  expect(navigate).not.toHaveBeenCalled();
});

/** Given a pending read, when the page closes, then its answer cannot refill the store. */
it("ignores the first load after unmount", async () => {
  const first = pending<typeof game>();
  answers.get_active_game = () => first.promise;
  const page = await openDashboard();
  page.unmount();
  useGameStore.getState().clearGame();
  await act(async () => first.resolve(game));
  expect(useGameStore.getState().gameState).toBeNull();
  expect(invoke).not.toHaveBeenCalledWith("get_career_stage");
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

function pending<T>() {
  let resolve!: (answer: T) => void;
  const promise = new Promise<T>((finish) => {
    resolve = finish;
  });
  return { promise, resolve };
}

async function requestClose() {
  expect(closeHandlers.size).toBe(1);
  const preventDefault = vi.fn();
  await act(async () => {
    for (const handler of closeHandlers) await handler({ preventDefault });
  });
  return preventDefault;
}

/** Given a dirty career, when a manual save finishes, then Saved lasts two seconds. */
it("flashes Saved for two seconds after a successful save", async () => {
  const save = pending<void>();
  answers.save_game = () => save.promise;
  await openDashboard();
  vi.useFakeTimers();
  fireEvent.click(button(i18n.t("common.save")));
  expect(invoke).toHaveBeenCalledWith("save_game", { careerToken: 17 });
  expect(button(i18n.t("dashboard.saving"))).toBeDisabled();
  expect(useGameStore.getState().isDirty).toBe(true);

  await act(async () => save.resolve());
  expect(useGameStore.getState().isDirty).toBe(false);
  expect(button(i18n.t("dashboard.saved"))).toBeEnabled();
  act(() => {
    vi.advanceTimersByTime(1999);
  });
  expect(button(i18n.t("dashboard.saved"))).toBeInTheDocument();
  act(() => {
    vi.advanceTimersByTime(1);
  });
  expect(button(i18n.t("common.save"))).toBeEnabled();
});

/** Given a Saved notice, when another save finishes a second later, then it gets two full seconds. */
it("shows Saved for two seconds from the second save", async () => {
  await openDashboard();
  vi.useFakeTimers();
  await act(async () => {
    fireEvent.click(button(i18n.t("common.save")));
  });
  expect(button(i18n.t("dashboard.saved"))).toBeEnabled();
  act(() => {
    vi.advanceTimersByTime(1000);
  });
  const second = pending<void>();
  answers.save_game = () => second.promise;
  fireEvent.click(button(i18n.t("dashboard.saved")));
  expect(button(i18n.t("dashboard.saving"))).toBeDisabled();
  await act(async () => second.resolve());
  expect(button(i18n.t("dashboard.saved"))).toBeEnabled();
  act(() => {
    vi.advanceTimersByTime(1999);
  });
  expect(button(i18n.t("dashboard.saved"))).toBeVisible();
  act(() => {
    vi.advanceTimersByTime(1);
  });
  expect(button(i18n.t("common.save"))).toBeEnabled();
});

/** Given a Saved notice, when the dashboard unmounts, then no notice timer remains. */
it("cancels the Saved timer on unmount", async () => {
  const page = await openDashboard();
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  await act(async () => {
    fireEvent.click(button(i18n.t("common.save")));
  });
  expect(button(i18n.t("dashboard.saved"))).toBeVisible();
  expect(vi.getTimerCount()).toBe(1);
  page.unmount();
  expect(vi.getTimerCount()).toBe(0);
});

/** Given a manual save, when the inbox changes at the same revision, then closing still asks. */
it("keeps an inbox change made during a manual save unsaved", async () => {
  const save = pending<void>();
  answers.save_game = () => save.promise;
  await openDashboard();
  fireEvent.click(button(i18n.t("common.save")));
  expect(button(i18n.t("dashboard.saving"))).toBeDisabled();
  act(() => {
    useGameStore.getState().setMessages([
      {
        id: "offer",
        subject: "Offer",
        body: "Offer accepted",
        sender: "Director",
        sender_role: "Director",
        date: "2026-07-10",
        read: true,
        category: "Transfer",
        priority: "Normal",
        actions: [],
        context: { team_id: "team-1", player_id: null, fixture_id: null, match_result: null },
      },
    ]);
  });
  await act(async () => save.resolve());
  expect(useGameStore.getState().isDirty).toBe(true);
  expect(button(i18n.t("common.save"))).toBeEnabled();
  expect(screen.getByRole("alert")).toHaveTextContent("Save again");
  expect(await requestClose()).toHaveBeenCalledOnce();
  expect(screen.getByRole("dialog", { name: i18n.t("closeConfirm.title") })).toBeVisible();
});

/** Given Save and Quit, when a newer game arrives, then the window stays open for another save. */
it("stops Save and Quit if the game changes during the save", async () => {
  const save = pending<void>();
  answers.save_game = () => save.promise;
  await openDashboard();
  expect(await requestClose()).toHaveBeenCalledOnce();
  fireEvent.click(button(i18n.t("closeConfirm.saveQuit")));
  expect(invoke).toHaveBeenCalledWith("save_game", { careerToken: 17 });
  game = { ...game, revision: 1 };
  await refresh();
  await act(async () => save.resolve());
  expect(destroy).not.toHaveBeenCalled();
  expect(useGameStore.getState().isDirty).toBe(true);
  expect(screen.getByRole("alert")).toHaveTextContent("Save again");
  expect(await requestClose()).toHaveBeenCalledOnce();
  expect(button(i18n.t("closeConfirm.saveQuit"))).toBeVisible();
});

/** Given Save and Quit, when a refresh brings the same game again, then the window still closes. */
it("quits after a save during which nothing changed", async () => {
  const save = pending<void>();
  answers.save_game = () => save.promise;
  await openDashboard();
  expect(await requestClose()).toHaveBeenCalledOnce();
  fireEvent.click(button(i18n.t("closeConfirm.saveQuit")));
  const before = useGameStore.getState().gameState;
  game = structuredClone(game);
  await refresh();
  expect(useGameStore.getState().gameState).not.toBe(before);
  await act(async () => save.resolve());
  expect(destroy).toHaveBeenCalledOnce();
  expect(screen.queryByRole("alert")).toBeNull();
});

async function openAnotherCareerDuringASave(save: Promise<void>) {
  answers.save_game = () => save;
  await openDashboard();
  expect(await requestClose()).toHaveBeenCalledOnce();
  fireEvent.click(button(i18n.t("closeConfirm.saveQuit")));
  game = { ...game, career_token: 18 };
  await refresh();
  expect(useGameStore.getState().gameState?.career_token).toBe(18);
}

/** Given Save and Quit, when another career opens first, then it stays open, unsaved and unwarned. */
it("ignores a save that finishes after another career opened", async () => {
  const save = pending<void>();
  await openAnotherCareerDuringASave(save.promise);
  await act(async () => save.resolve());
  expect(destroy).not.toHaveBeenCalled();
  expect(useGameStore.getState().isDirty).toBe(true);
  expect(screen.queryByRole("alert")).toBeNull();
  expect(button(i18n.t("common.save"))).toBeEnabled();
});

/** Given Save and Quit, when it fails after another career opened, then that one shows no error. */
it("keeps a failed save's reason out of the next career", async () => {
  const log = vi.spyOn(console, "error").mockImplementation(() => undefined);
  const save = pending<void>();
  await openAnotherCareerDuringASave(
    save.promise.then(() => Promise.reject(new Error("disk full"))),
  );
  await act(async () => save.resolve());
  expect(log).toHaveBeenCalledWith("Failed to save:", expect.any(Error));
  expect(screen.queryByRole("alert")).toBeNull();
  expect(button(i18n.t("common.save"))).toBeEnabled();
});

/** Given a disk error, when Save fails, then the reason stays visible and closing still asks. */
it("keeps a failed manual save dirty and asks before closing", async () => {
  answers.save_game = () => Promise.reject(new Error("disk unavailable"));
  await openDashboard();
  fireEvent.click(button(i18n.t("common.save")));
  expect(await screen.findByRole("alert")).toHaveTextContent("disk unavailable");
  expect(button(i18n.t("common.save"))).toBeEnabled();
  expect(useGameStore.getState().isDirty).toBe(true);
  expect(await requestClose()).toHaveBeenCalledOnce();
  expect(screen.getByRole("dialog", { name: i18n.t("closeConfirm.title") })).toBeVisible();
});

/** Given a failed Save and Quit, when the player retries closing, then the unsaved game still asks. */
it("keeps the unsaved career open after Save and Quit fails", async () => {
  answers.save_game = () => Promise.reject(new Error("disk full"));
  await openDashboard();
  expect(await requestClose()).toHaveBeenCalledOnce();
  fireEvent.click(button(i18n.t("closeConfirm.saveQuit")));
  expect(await screen.findByRole("alert")).toHaveTextContent("disk full");
  expect(destroy).not.toHaveBeenCalled();
  expect(useGameStore.getState().isDirty).toBe(true);
  expect(await requestClose()).toHaveBeenCalledOnce();
  expect(button(i18n.t("closeConfirm.saveQuit"))).toBeVisible();
});

/** Given unsaved changes, when Quit fails, then the next close asks again. */
it("asks about unsaved changes again after the window fails to close", async () => {
  destroy.mockRejectedValueOnce(new Error("window busy"));
  await openDashboard();
  expect(await requestClose()).toHaveBeenCalledOnce();
  fireEvent.click(button(i18n.t("closeConfirm.quitNoSave")));
  expect(await screen.findByRole("alert")).toHaveTextContent("window busy");
  expect(destroy).toHaveBeenCalledOnce();
  expect(useGameStore.getState().isDirty).toBe(true);
  expect(await requestClose()).toHaveBeenCalledOnce();
  expect(screen.getByRole("dialog", { name: i18n.t("closeConfirm.title") })).toBeVisible();
});

/** Given a saved career, when the window closes, then no confirmation blocks it. */
it("lets a clean career close and removes the window listener on unmount", async () => {
  const page = await openDashboard();
  act(() => useGameStore.getState().markClean());
  await Promise.resolve();
  expect(await requestClose()).not.toHaveBeenCalled();
  expect(screen.queryByRole("dialog", { name: i18n.t("closeConfirm.title") })).toBeNull();
  page.unmount();
  await Promise.resolve();
  expect(closeHandlers.size).toBe(0);
});

/** Given a slow exit, when the player confirms, then the game stays until the backend finishes. */
it("waits for Save and Exit before clearing the career", async () => {
  const exit = pending<void>();
  answers.exit_to_menu = () => exit.promise;
  await openDashboard();
  fireEvent.click(button(i18n.t("dashboard.exitToMenu")));
  fireEvent.click(button(i18n.t("exitConfirm.saveExit")));
  expect(screen.getByRole("dialog", { name: i18n.t("exitConfirm.savingTitle") })).toBeVisible();
  expect(useGameStore.getState().hasActiveGame).toBe(true);
  expect(navigate).not.toHaveBeenCalled();
  await act(async () => exit.resolve());
  expect(useGameStore.getState().hasActiveGame).toBe(false);
  expect(navigate).toHaveBeenCalledWith("/");
});

/** Given a fitness warning, when another career opens at the same club, then only its count shows. */
it("drops the old career's fitness warning while the new squad is being checked", async () => {
  const warning = (count: number) => i18n.t("dashboard.alerts.exhausted", { count });
  const tired = (count: number) =>
    createSquadFitness({ critical_count: count, exhausted_count: count, warning: "Critical" });
  answers.get_squad_fitness = () => tired(3);
  await openDashboard();
  expect(button(warning(3))).toBeVisible();

  const next = pending<ReturnType<typeof createSquadFitness>>();
  answers.get_squad_fitness = () => next.promise;
  game = { ...game, career_token: 18 };
  await refresh();
  expect(screen.queryByRole("button", { name: warning(3) })).toBeNull();

  await act(async () => next.resolve(tired(4)));
  expect(button(warning(4))).toBeVisible();
});

/** Given three unread messages, one urgent, when Home opens, then the badge and the alert say so. */
it("shows the backend's count of unread and urgent mail", async () => {
  answers.get_unread_mail = () => ({ unread: 3, urgent: 1 });
  await openDashboard();
  expect(button("Inbox (3)")).toBeVisible();
  expect(button("1 urgent message(s) unread")).toBeVisible();
});

/** What the backend sends for a saved eleven with `player` injured in it. */
function injuredStarter(player: string): TimeBlocker {
  return {
    id: "injured_xi",
    severity: "warn",
    tab: "Squad",
    text_key: "notifications.blockers.injuredXi",
    text_params: { count: "1", players: player },
  };
}

const injured = (player: string) => ({
  name: `1 injured player(s) in Starting XI: ${player}`,
});
const unchecked = () => ({ name: i18n.t("dashboard.alerts.lineupUnavailable") });

/** Given a saved eleven the backend objects to, when Home opens, then the alert is its own text. */
it("shows what the backend says of the starting eleven", async () => {
  answers.check_blocking_actions = () => [injuredStarter("Barbosa")];
  await openDashboard();
  expect(screen.getByRole("button", injured("Barbosa"))).toBeVisible();
});

/** Given a check that fails, when Home opens, then it says so: silence would read as all clear. */
it("says when the starting eleven could not be checked", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  answers.check_blocking_actions = () => Promise.reject(new Error("offline"));
  await openDashboard();
  expect(screen.getByRole("button", unchecked())).toBeVisible();
});

/** Given a check that failed, when the game changes and it answers, then the notice goes. */
it("drops the notice once the starting eleven has been checked", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  answers.check_blocking_actions = () => Promise.reject(new Error("offline"));
  await openDashboard();
  expect(screen.getByRole("button", unchecked())).toBeVisible();
  answers.check_blocking_actions = () => [];
  game = { ...game, revision: 1 };
  await refresh();
  expect(screen.queryByRole("button", unchecked())).toBeNull();
});

/** Given an injured starter, when another career opens at the same club, then only its own shows. */
it("drops the old career's eleven while the new one is being checked", async () => {
  answers.check_blocking_actions = () => [injuredStarter("Barbosa")];
  await openDashboard();
  expect(screen.getByRole("button", injured("Barbosa"))).toBeVisible();

  const next = pending<TimeBlocker[]>();
  answers.check_blocking_actions = () => next.promise;
  game = { ...game, career_token: 18 };
  await refresh();
  expect(screen.queryByRole("button", injured("Barbosa"))).toBeNull();

  await act(async () => next.resolve([injuredStarter("Silva")]));
  expect(screen.getByRole("button", injured("Silva"))).toBeVisible();
});

/** Given a manager with no club, when the dashboard opens, then no eleven is asked about. */
it("does not check the eleven of a manager without a club", async () => {
  game = { ...game, manager: { ...game.manager, team_id: null } };
  useGameStore.getState().setGameState(game);
  await openDashboard();
  expect(invoke).not.toHaveBeenCalledWith("check_blocking_actions");
  expect(screen.queryByRole("button", unchecked())).toBeNull();
});

function criticalFinances() {
  return { snapshot: { ...createBackendFinanceSnapshot(), runway_status: "critical" } };
}

const crisis = { name: /^Finances critical/ };

/** Given a crisis, when another career takes over the same club, then it starts without that alert. */
it("hides the old career's finance warning while the same club awaits its verdict", async () => {
  answers.get_finance_snapshot = criticalFinances;
  await openDashboard();
  expect(screen.getByRole("button", crisis)).toBeVisible();

  const next = pending<ReturnType<typeof criticalFinances>>();
  answers.get_finance_snapshot = () => next.promise;
  game = { ...game, career_token: 18 };
  await refresh();
  expect(useGameStore.getState().gameState?.career_token).toBe(18);
  expect(screen.queryByRole("button", crisis)).toBeNull();
  await act(async () => next.resolve(criticalFinances()));
  expect(screen.getByRole("button", crisis)).toBeVisible();
});

/** Given a crisis, when the same career refreshes, then the warning stays until the new verdict. */
it("keeps the finance warning during an ordinary refresh", async () => {
  answers.get_finance_snapshot = criticalFinances;
  await openDashboard();
  expect(screen.getByRole("button", crisis)).toBeVisible();
  const next = pending<{ snapshot: ReturnType<typeof createBackendFinanceSnapshot> }>();
  answers.get_finance_snapshot = () => next.promise;
  game = { ...game, revision: 1 };
  await refresh();
  expect(screen.getByRole("button", crisis)).toBeVisible();
  await act(async () => next.resolve({ snapshot: createBackendFinanceSnapshot() }));
  expect(screen.queryByRole("button", crisis)).toBeNull();
});

/**
 * Given an outstanding verdict, when the page closes and opens, then only the new request counts.
 * Activity tears down effects but keeps state, so React cannot hide a late write by discarding it.
 */
it("ignores the finance reply from before the page closed", async () => {
  const oldRequest = pending<ReturnType<typeof criticalFinances>>();
  const newRequest = pending<ReturnType<typeof criticalFinances>>();
  const ask = vi.fn().mockReturnValueOnce(oldRequest.promise).mockReturnValue(newRequest.promise);
  answers.get_finance_snapshot = ask;
  const dashboard = (mode: "visible" | "hidden") => (
    <Activity mode={mode}>
      <Dashboard />
    </Activity>
  );
  const page = render(dashboard("visible"));
  expect(ask).toHaveBeenCalledOnce();
  page.rerender(dashboard("hidden"));
  page.rerender(dashboard("visible"));
  expect(ask).toHaveBeenCalledTimes(2);
  await act(async () => oldRequest.resolve(criticalFinances()));
  expect(screen.queryByRole("button", crisis)).toBeNull();
  await act(async () => newRequest.resolve(criticalFinances()));
  expect(screen.getByRole("button", crisis)).toBeVisible();
});

/** Given a club change, when the previous answer arrives last, then the new club keeps its warning. */
it("keeps the new club's verdict when the old club answers last", async () => {
  const oldRequest = pending<{ snapshot: ReturnType<typeof createBackendFinanceSnapshot> }>();
  answers.get_finance_snapshot = () => oldRequest.promise;
  await openDashboard();
  expect(invoke).toHaveBeenCalledWith("get_finance_snapshot", { teamId: "team-1" });
  answers.get_finance_snapshot = criticalFinances;
  game = { ...game, manager: { ...game.manager, team_id: "team-2" } };
  await refresh();
  expect(screen.getByRole("button", crisis)).toBeVisible();
  await act(async () => oldRequest.resolve({ snapshot: createBackendFinanceSnapshot() }));
  expect(screen.getByRole("button", crisis)).toBeVisible();
});

/** Given a finance warning, when the same club's refresh fails, then the stale warning goes. */
it("drops the previous verdict when a finance refresh fails", async () => {
  answers.get_finance_snapshot = criticalFinances;
  await openDashboard();
  expect(screen.getByRole("button", crisis)).toBeVisible();
  game = { ...game };
  answers.get_finance_snapshot = () => Promise.reject(new Error("offline"));
  await refresh();
  expect(screen.queryByRole("button", crisis)).toBeNull();
});

/** Given two saves for the same manager, when each reopens, then only its own visits return. */
it("remembers onboarding pages separately for each save", async () => {
  const storage = installRecordingStorage();
  const visited = () => screen.getByRole("status", { name: "Visited pages" });
  try {
    const first = await openDashboard();
    fireEvent.click(button("Squad"));
    fireEvent.click(button("Inbox"));
    expect(visited().textContent).toBe("Squad");
    first.unmount();

    answers.get_active_save_id = () => "second";
    const second = await openDashboard();
    expect(visited()).toBeEmptyDOMElement();
    fireEvent.click(button("Staff"));
    expect(visited().textContent).toBe("Staff");
    second.unmount();

    answers.get_active_save_id = () => "first";
    await openDashboard();
    expect(visited().textContent).toBe("Squad");
  } finally {
    storage.restore();
  }
});

/** Given a saved Staff visit, when a career loads on Squad, then it adds Squad to that save. */
it("loads past visits before recording the opening tab", async () => {
  const storage = installRecordingStorage();
  try {
    const key = "ofm-onboarding-visited-tabs:save:first";
    window.localStorage.setItem(key, '["Staff"]');
    await openDashboard("Squad");
    expect(window.localStorage.getItem(key)).toBe('["Staff","Squad"]');
  } finally {
    storage.restore();
  }
});

/** Given a background player, when his identity changes, then the old queue stops before the new one. */
it("prewarms portraits once per key and cancels on replacement and unmount", async () => {
  const cancelFirst = vi.fn();
  const cancelSecond = vi.fn();
  const queue = vi
    .spyOn(portraits, "queueBackgroundPortraitPrewarm")
    .mockReturnValueOnce(cancelFirst)
    .mockReturnValue(cancelSecond);
  const opponent = { ...game.players[0], id: "opponent", team_id: "team-2" };
  game = { ...game, players: [...game.players, opponent] };
  useGameStore.getState().setGameState(game);
  const page = await openDashboard();
  expect(queue).toHaveBeenCalledWith(game);
  game = { ...game };
  await refresh();
  expect(queue).toHaveBeenCalledOnce();
  expect(cancelFirst).not.toHaveBeenCalled();

  game = { ...game, players: [game.players[0], { ...opponent, id: "replacement" }] };
  await refresh();
  expect(cancelFirst).toHaveBeenCalledOnce();
  expect(queue).toHaveBeenCalledTimes(2);
  expect(queue).toHaveBeenLastCalledWith(game);
  expect(cancelFirst.mock.invocationCallOrder[0]).toBeLessThan(queue.mock.invocationCallOrder[1]);
  page.unmount();
  expect(cancelSecond).toHaveBeenCalledOnce();
});

/** Given the club's Squad page, when the manager loses the job, then Home replaces Squad. */
it("returns to Home after losing the job on a club page", async () => {
  await openDashboard("Squad");
  expect(screen.getByRole("heading", { name: "Squad" })).toBeVisible();
  game = { ...game, manager: { ...game.manager, team_id: null } };
  answers.get_career_stage = () => "unemployed";
  await refresh();
  expect(screen.getByRole("heading", { name: "Home" })).toBeVisible();
  expect(button("Home")).toHaveAttribute("aria-current", "page");
  expect(navigate).not.toHaveBeenCalled();
});

/** Given the Inbox, when the manager loses the job, then the open page remains available. */
it("keeps a non-club page after losing the job", async () => {
  await openDashboard("Inbox");
  game = { ...game, manager: { ...game.manager, team_id: null } };
  answers.get_career_stage = () => "unemployed";
  await refresh();
  expect(screen.queryByRole("button", { name: "Squad" })).toBeNull();
  expect(screen.getByRole("heading", { name: "Inbox" })).toBeVisible();
});

/** Given a club found by search, when its player opens, then Back returns to that club. */
it("keeps the searched club behind the player opened from it", async () => {
  await openDashboard();
  const search = screen.getByRole("textbox", { name: i18n.t("common.search") });
  fireEvent.focus(search);
  fireEvent.change(search, { target: { value: "Alpha" } });
  fireEvent.click(button(/Alpha FC/));
  expect(screen.getByRole("heading", { name: "Alpha FC" })).toBeVisible();
  fireEvent.click(button("Open striker"));
  expect(screen.getByRole("heading", { name: "J. Smith" })).toBeVisible();
  fireEvent.click(button(i18n.t("common.back")));
  expect(screen.getByRole("heading", { name: "Alpha FC" })).toBeVisible();
});

/** Given a match today, when the player picks spectator mode, then the choice reaches confirmation. */
it("closes the mode menu and confirms the match in the selected mode", async () => {
  const league = foreignLeagueStillPlaying();
  league.fixtures = [
    {
      ...league.fixtures[1],
      date: "2026-07-10",
      home_team_id: "team-1",
      away_team_id: "team-2",
    },
  ];
  game = { ...game, competitions: [league] };
  await openDashboard();
  const toggle = button(i18n.t("dashboard.matchModeMenu"));
  fireEvent.click(toggle);
  fireEvent.click(button(/^Watch as Spectator/));
  expect(toggle).toHaveAttribute("aria-expanded", "false");
  fireEvent.click(button(i18n.t("continueMenu.watchSpectator")));
  expect(screen.getByRole("dialog", { name: "Match Day" })).toHaveTextContent(
    i18n.t("continueMenu.watchSpectatorDesc"),
  );
});
