import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { createInstance } from "i18next";
import { beforeEach, describe, expect, it, vi } from "vitest";

import en from "../i18n/locales/en.json";
import type { CrashNotice } from "../store/generated/CrashNotice";
import MainMenu from "./MainMenu";

const english = createInstance();
await english.init({
  lng: "en",
  resources: { en: { translation: en } },
  interpolation: { escapeValue: false },
});
const t = english.t.bind(english);

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => undefined) }));
vi.mock("react-router-dom", () => ({ useNavigate: () => () => undefined }));
vi.mock("react-i18next", async (importOriginal) => ({
  ...(await importOriginal<typeof import("react-i18next")>()),
  useTranslation: () => ({ t, i18n: english }),
}));
// It needs the app's theme provider, and has no part in this.
vi.mock("../components/ui/ThemeToggle", () => ({ ThemeToggle: () => null }));

const CRASH: CrashNotice = {
  occurred_at: "2026-10-02T21:14:00+00:00",
  app_version: "0.3.0",
  message: "index out of bounds reading ~/.local/share/ofm/saves/a.db",
};

/** The backend after a crash, with no career open and nothing else for the menu to ask about. */
async function backendAfterACrash(command: string): Promise<unknown> {
  switch (command) {
    case "crash_notice":
      return CRASH;
    case "get_active_game":
      throw "be.error.noActiveGameSession";
    case "get_manager_profiles":
    case "list_installed_packages":
      return [];
    default:
      return null;
  }
}

const whatHappened = () => screen.getByLabelText(new RegExp(`^${en.reportBug.whatHappened}`));

/** The menu, once the crash prompt has been accepted. */
async function reportTheCrash(): Promise<void> {
  render(<MainMenu />);
  const prompt = await screen.findByRole("dialog", { name: en.crashPrompt.title });
  await act(async () => {
    fireEvent.click(within(prompt).getByRole("button", { name: en.crashPrompt.report }));
  });
}

describe("MainMenu after a crash", () => {
  beforeEach(() => {
    vi.mocked(invoke).mockReset().mockImplementation(backendAfterACrash);
  });

  /**
   * Given the last session crashed,
   * when the player accepts the main menu's offer to report it,
   * then the bug report opens with "what happened" already saying when, which version and what
   * the game said (#569).
   */
  it("opens the bug report with what the crash prompt knows", async () => {
    await reportTheCrash();

    expect(whatHappened()).toHaveValue(
      "The game closed unexpectedly on 2 October 2026 (version 0.3.0). " +
        "The error was: index out of bounds reading ~/.local/share/ofm/saves/a.db",
    );
  });

  /**
   * Given a crash report the player opened and closed,
   * when they open the bug report from the menu's own button,
   * then it is blank: that report is about something else.
   */
  it("opens a blank bug report from the menu button afterwards", async () => {
    await reportTheCrash();
    fireEvent.click(
      within(screen.getByRole("dialog")).getByRole("button", { name: en.common.close }),
    );
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

    fireEvent.click(screen.getByRole("button", { name: en.menu.reportBug }));

    expect(whatHappened()).toHaveValue("");
  });
});
