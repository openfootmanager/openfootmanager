import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { createInstance } from "i18next";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { i18nReady } from "../i18n";
import ptBR from "../i18n/locales/pt-BR.json";
import { showError } from "../lib/errorDialog";
import type { MissedDaysProgress } from "../store/generated/MissedDaysProgress";
import type { FakeChannel } from "../test-utils/tauriChannel";
import MainMenu from "./MainMenu";

const portuguese = createInstance();
await portuguese.init({
  lng: "pt-BR",
  resources: { "pt-BR": { translation: ptBR } },
  interpolation: { escapeValue: false },
});
const t = portuguese.t.bind(portuguese);
const navigate = vi.hoisted(() => vi.fn());

vi.mock("@tauri-apps/api/core", async () => {
  const { FakeChannel } = await import("../test-utils/tauriChannel");
  return { invoke: vi.fn(), Channel: FakeChannel };
});
vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => undefined) }));
vi.mock("react-router-dom", () => ({ useNavigate: () => navigate }));
vi.mock("react-i18next", async (importOriginal) => ({
  ...(await importOriginal<typeof import("react-i18next")>()),
  useTranslation: () => ({ t, i18n: portuguese }),
}));
vi.mock("../store/gameStore", () => {
  const store = { setGameActive: vi.fn(), setGameState: vi.fn() };
  return { useGameStore: (selector: (state: typeof store) => unknown) => selector(store) };
});
vi.mock("../lib/errorDialog", () => ({ showError: vi.fn() }));
vi.mock("../components/menu/StartupPrompts", () => ({ StartupPrompts: () => null }));
// It needs the app's theme provider, and has no part in this.
vi.mock("../components/ui/ThemeToggle", () => ({ ThemeToggle: () => null }));
// The two steps before the world screen, each with a button to get past it.
vi.mock("../components/menu/CreateManagerForm", () => ({
  default: ({
    onChange,
    onSubmit,
  }: {
    onChange: (field: string, value: string) => void;
    onSubmit: (event: React.FormEvent) => void;
  }) => (
    <form onSubmit={onSubmit}>
      <button
        type="button"
        onClick={() => {
          onChange("firstName", "Ada");
          onChange("lastName", "Lovelace");
          onChange("dob", "1980-01-01");
          onChange("startYear", "2032");
          onChange("nationality", "GB");
        }}
      >
        fill-in
      </button>
      <button type="submit">to-packages</button>
    </form>
  ),
}));
vi.mock("../components/menu/PackageBuildStep", () => ({
  default: ({ onNext }: { onNext: () => void }) => (
    <button type="button" onClick={onNext}>
      to-world
    </button>
  ),
}));

const LABEL = "Disputando as últimas três temporadas";

async function goToTheWorldScreen() {
  fireEvent.click(screen.getByRole("button", { name: ptBR.menu.newGame }));
  fireEvent.click(await screen.findByRole("button", { name: "fill-in" }));
  fireEvent.click(screen.getByRole("button", { name: "to-packages" }));
  fireEvent.click(await screen.findByRole("button", { name: "to-world" }));
}

/**
 * Starts a new game from the world screen, with a backend that has not answered. The test plays the
 * backend: `playDays` reports days of the past, `finish` answers with the game and `refuse` fails it.
 */
async function startAGame() {
  let finish: (game: unknown) => void = () => {};
  let refuse: (error: string) => void = () => {};
  vi.mocked(invoke).mockImplementation(async (command) => {
    switch (command) {
      case "get_active_game":
        throw "be.error.noActiveGameSession";
      case "get_manager_profiles":
      case "list_installed_packages":
        return [];
      case "save_manager_profile":
        return { id: "profile-1", first_name: "Ada", created_at: "2032-07-01", last_used_at: null };
      case "start_new_game":
        return await new Promise((resolve, reject) => {
          finish = resolve;
          refuse = reject;
        });
      default:
        return null;
    }
  });
  render(<MainMenu />);
  await goToTheWorldScreen();
  fireEvent.click(await screen.findByRole("button", { name: ptBR.worldSelect.startCareer }));
  await screen.findByRole("button", { name: ptBR.worldSelect.creatingWorld });

  const call = vi.mocked(invoke).mock.calls.find(([command]) => command === "start_new_game");
  if (!call) throw new Error("no game was asked for");
  const { onProgress } = call[1] as unknown as { onProgress: FakeChannel<MissedDaysProgress> };
  return {
    playDays: (progress: MissedDaysProgress) => act(() => onProgress.onmessage(progress)),
    finish: () => act(async () => finish({ id: "game-1" })),
    refuse: (error: string) => act(async () => refuse(error)),
  };
}

describe("MainMenu while a world is built", () => {
  beforeEach(async () => {
    await i18nReady;
    vi.mocked(invoke).mockReset();
    vi.mocked(showError).mockReset();
    navigate.mockReset();
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  /**
   * Given a world being built, in Portuguese
   * When the backend says 90 of the 360 days of its past are played
   * Then a progress bar named for those seasons stands at a quarter, with the days in words
   */
  it("shows how many days of the past are played", async () => {
    const backend = await startAGame();
    expect(screen.queryByRole("progressbar")).toBeNull();

    backend.playDays({ days_played: 90, days: 360 });

    expect(screen.getByRole("progressbar", { name: LABEL })).toHaveAttribute("aria-valuenow", "25");
    expect(
      screen.getByText(t("common.dayOfTotal", { played: 90, total: 360 })),
    ).toBeInTheDocument();
  });

  /**
   * Given a world being built, which would open over a career loaded in the meantime
   * When the player tries to go back or close the world screen
   * Then the screen stays, and can be left again once the world could not be built
   */
  it("cannot be left while the world is built", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const backend = await startAGame();
    const close = screen.getByRole("button", { name: ptBR.common.close });
    const back = screen.getByRole("button", { name: ptBR.common.back });

    expect(close).toBeDisabled();
    expect(back).toBeDisabled();

    await backend.refuse("be.error.createManager.invalidStartPhase");

    await waitFor(() => expect(close).toBeEnabled());
    expect(back).toBeEnabled();
  });

  /**
   * Given a world whose past has been played
   * When the backend answers with the game
   * Then the bar is gone and the player chooses a club
   */
  it("takes the bar away once the world is built", async () => {
    const backend = await startAGame();
    backend.playDays({ days_played: 360, days: 360 });

    await backend.finish();

    await waitFor(() => expect(navigate).toHaveBeenCalledWith("/select-team"));
    expect(screen.queryByRole("progressbar")).toBeNull();
  });

  /**
   * Given a world being built, with part of its past played
   * When the backend fails to build it
   * Then the player is told, the bar is gone, and the career can be started again
   */
  it("takes the bar away when the world cannot be built", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const backend = await startAGame();
    backend.playDays({ days_played: 90, days: 360 });

    await backend.refuse("be.error.createManager.invalidStartPhase");

    await waitFor(() => expect(showError).toHaveBeenCalledOnce());
    expect(screen.queryByRole("progressbar")).toBeNull();
    expect(screen.getByRole("button", { name: ptBR.worldSelect.startCareer })).toBeEnabled();
    expect(navigate).not.toHaveBeenCalled();
  });
});
