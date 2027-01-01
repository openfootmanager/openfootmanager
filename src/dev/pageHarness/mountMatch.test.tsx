import { act, screen, waitFor, within } from "@testing-library/react";
import { clearMocks } from "@tauri-apps/api/mocks";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import { i18nReady } from "../../i18n";
import { readStyleGuideOptions } from "../styleGuide/styleGuideOptions";
import { HARNESS_MATCHES, type HarnessMatch } from "./harnessPage";
import { mountMatchHarness } from "./mountMatch";

beforeAll(async () => {
  // jsdom has no matchMedia; ThemeProvider asks it for the system theme.
  Object.defineProperty(window, "matchMedia", {
    writable: true,
    value: vi.fn().mockImplementation((query: string) => ({
      matches: false,
      media: query,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    })),
  });
  await i18nReady;
});

let mounted: Awaited<ReturnType<typeof mountMatchHarness>> | null = null;

afterEach(async () => {
  await act(async () => mounted?.unmount());
  mounted = null;
  clearMocks();
  document.body.innerHTML = "";
});

const buttonsOf = (prompt: ReturnType<typeof within>) =>
  prompt.getAllByRole("button").map((button: HTMLElement) => button.textContent);

/** What each case is there to show, by what only it draws in the prompt. */
const SHOWS: Record<HarnessMatch, (prompt: ReturnType<typeof within>) => void> = {
  injured: (prompt) =>
    expect(prompt.getByRole("button", { name: "Make Substitution" })).toBeInTheDocument(),
  injuredNoSubs: (prompt) => expect(buttonsOf(prompt)).toEqual(["Continue"]),
  sentOff: (prompt) =>
    expect(prompt.getByRole("button", { name: "Change shape" })).toBeInTheDocument(),
  keeperInjured: (prompt) =>
    expect(prompt.getByRole("button", { name: /^Bring on / })).toBeInTheDocument(),
  keeperSentOff: (prompt) =>
    expect(buttonsOf(prompt)).toEqual(["Put an outfielder in goal", "Make Substitution"]),
  goalkeeperPicker: (prompt) => expect(prompt.getAllByRole("radio")).toHaveLength(10),
};

describe("the live match on the page harness", () => {
  /**
   * Given each of the harness's matches
   * When its first minute has been played
   * Then the prompt asks what the case is there to show, and the fixture answered everything the
   *      screen asked for.
   */
  it.each(HARNESS_MATCHES)("asks the manager about a lost player: %s", async (match) => {
    const root = document.createElement("div");
    document.body.append(root);
    await act(async () => {
      mounted = await mountMatchHarness(root, match, readStyleGuideOptions(""), "en");
    });

    await waitFor(() => SHOWS[match](within(screen.getByRole("alertdialog"))), { timeout: 5_000 });

    expect(window.__pageHarness?.unanswered).toEqual([]);
  });
});
