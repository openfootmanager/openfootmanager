import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { createInstance } from "i18next";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { i18nReady } from "../i18n";
import en from "../i18n/locales/en.json";
import { showError } from "../lib/errorDialog";
import type { MissedDaysProgress } from "../store/generated/MissedDaysProgress";
import type { SaveEntryView } from "../store/generated/SaveEntryView";
import type { FakeChannel } from "../test-utils/tauriChannel";
import MainMenu from "./MainMenu";

const english = createInstance();
await english.init({
  lng: "en",
  resources: { en: { translation: en } },
  interpolation: { escapeValue: false },
});
const t = english.t.bind(english);
const navigate = vi.hoisted(() => vi.fn());

vi.mock("@tauri-apps/api/core", async () => {
  const { FakeChannel } = await import("../test-utils/tauriChannel");
  return { invoke: vi.fn(), Channel: FakeChannel };
});
vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => undefined) }));
vi.mock("react-router-dom", () => ({ useNavigate: () => navigate }));
vi.mock("react-i18next", async (importOriginal) => ({
  ...(await importOriginal<typeof import("react-i18next")>()),
  useTranslation: () => ({ t, i18n: english }),
}));
vi.mock("../store/gameStore", () => {
  const store = { setGameActive: vi.fn(), setGameState: vi.fn() };
  return { useGameStore: (selector: (state: typeof store) => unknown) => selector(store) };
});
vi.mock("../lib/errorDialog", () => ({ showError: vi.fn() }));
vi.mock("../services/portraitService", () => ({ prewarmManagerSquadPortraits: vi.fn() }));
vi.mock("../components/menu/StartupPrompts", () => ({ StartupPrompts: () => null }));
// It needs the app's theme provider, and has no part in this.
vi.mock("../components/ui/ThemeToggle", () => ({ ThemeToggle: () => null }));

const SAVE: SaveEntryView = {
  id: "save-1",
  name: "Old Save",
  manager_name: "Jane Doe",
  team_name: "Alpha FC",
  db_filename: "save-1.db",
  checksum: "abc",
  created_at: "2026-08-01T00:00:00Z",
  last_played_at: "2026-08-02T00:00:00Z",
  game_date: "2026-08-15T00:00:00+00:00",
  days_elapsed: 45,
};

/**
 * Opens the Load Game list and presses its one save, with a backend that has not answered. The test
 * plays the backend: `playDays` reports missed days, `open` answers that the save is loaded and
 * `refuse` fails it.
 */
async function loadTheSave() {
  let loaded = false;
  let open: (managerName: string) => void = () => {};
  let refuse: (error: string) => void = () => {};
  vi.mocked(invoke).mockImplementation(async (command) => {
    switch (command) {
      case "get_active_game":
        if (!loaded) throw "be.error.noActiveGameSession";
        return { manager: { team_id: "team-1" }, players: [], teams: [] };
      case "get_career_stage":
        return "employed";
      case "get_saves":
        return [SAVE];
      case "get_manager_profiles":
      case "list_installed_packages":
      case "get_unread_save_files":
        return [];
      case "load_game":
        return await new Promise<string>((resolve, reject) => {
          open = resolve;
          refuse = reject;
        });
      default:
        return null;
    }
  });
  render(<MainMenu />);
  fireEvent.click(screen.getByText(en.menu.loadGame));
  fireEvent.click(await screen.findByText(SAVE.name));
  await screen.findByRole("button", { name: /Old Save.*Loading/ });

  const call = vi.mocked(invoke).mock.calls.find(([command]) => command === "load_game");
  if (!call) throw new Error("no save was asked for");
  const { onProgress } = call[1] as unknown as { onProgress: FakeChannel<MissedDaysProgress> };
  return {
    playDays: (progress: MissedDaysProgress) => act(() => onProgress.onmessage(progress)),
    open: () =>
      act(async () => {
        loaded = true;
        open(SAVE.manager_name);
      }),
    refuse: (error: string) => act(async () => refuse(error)),
  };
}

describe("MainMenu while a save loads", () => {
  beforeEach(() => {
    vi.mocked(invoke).mockReset();
    vi.mocked(showError).mockReset();
    navigate.mockReset();
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  /**
   * Given a save that missed matches over 48 days, being loaded
   * When the backend says 12 of those days are played
   * Then a progress bar named for those matches stands at a quarter, with the days in words
   */
  it("shows how many of the missed days are played", async () => {
    const backend = await loadTheSave();

    backend.playDays({ days_played: 12, days: 48 });

    expect(
      screen.getByRole("progressbar", { name: "Playing the matches this save missed" }),
    ).toHaveAttribute("aria-valuenow", "25");
    expect(screen.getByText("Day 12 of 48")).toBeInTheDocument();
  });

  /**
   * Given a save being loaded, with 12 of its 48 missed days played, whose list the player closed
   * When the player opens the list again
   * Then the save is there at once with the bar where it was, and the saves are not listed anew
   */
  it("shows the days played when the list is closed and opened again", async () => {
    const backend = await loadTheSave();
    backend.playDays({ days_played: 12, days: 48 });
    fireEvent.click(screen.getByRole("button", { name: en.common.close }));
    expect(screen.queryByRole("progressbar")).toBeNull();

    fireEvent.click(screen.getByText(en.menu.loadGame));

    expect(screen.getByRole("button", { name: /Old Save.*Loading/ })).toBeInTheDocument();
    expect(screen.getByText("Day 12 of 48")).toBeInTheDocument();
    const listings = vi.mocked(invoke).mock.calls.filter(([command]) => command === "get_saves");
    expect(listings).toHaveLength(1);
  });

  /**
   * Given a save that missed no match, so the backend reports no day
   * When it is being loaded
   * Then there is no progress bar
   */
  it("shows no progress bar for a save that missed no match", async () => {
    await loadTheSave();

    expect(screen.queryByRole("progressbar")).toBeNull();
  });

  /**
   * Given a save being loaded, with all of its missed days played
   * When the backend says that it is loaded
   * Then the bar is gone and the career opens
   */
  it("takes the bar away once the save is loaded", async () => {
    const backend = await loadTheSave();
    backend.playDays({ days_played: 48, days: 48 });

    await backend.open();

    await waitFor(() => expect(navigate).toHaveBeenCalledWith("/dashboard"));
    expect(screen.queryByRole("progressbar")).toBeNull();
  });

  /**
   * Given a save being loaded, with some of its missed days played
   * When the load fails
   * Then the player is told, the bar is gone, and the save can be chosen again
   */
  it("takes the bar away when the load fails", async () => {
    await i18nReady;
    vi.spyOn(console, "error").mockImplementation(() => {});
    const backend = await loadTheSave();
    backend.playDays({ days_played: 12, days: 48 });

    await backend.refuse("be.error.saveNotFound?saveId=save-1");

    await waitFor(() => expect(showError).toHaveBeenCalledOnce());
    expect(screen.queryByRole("progressbar")).toBeNull();
    expect(screen.getByRole("button", { name: /Old Save/ })).toHaveAttribute(
      "aria-disabled",
      "false",
    );
    expect(navigate).not.toHaveBeenCalled();
  });
});
