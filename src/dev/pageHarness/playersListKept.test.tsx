import { act, fireEvent, within } from "@testing-library/react";
import { clearMocks } from "@tauri-apps/api/mocks";
import { afterEach, beforeAll, expect, it, vi } from "vitest";

import { i18nReady } from "../../i18n";
import { useGameStore } from "../../store/gameStore";
import { readStyleGuideOptions } from "../styleGuide/styleGuideOptions";
import { mountPageHarness } from "./mount";

beforeAll(async () => {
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

let mounted: Awaited<ReturnType<typeof mountPageHarness>> | null = null;

afterEach(async () => {
  await act(async () => mounted?.unmount());
  mounted = null;
  vi.restoreAllMocks();
  clearMocks();
  useGameStore.getState().clearGame();
  document.body.innerHTML = "";
});

/**
 * Given the Players page of the real dashboard, sorted by age from the table's header
 * When the manager opens a player's profile and comes back
 * Then the page is still sorted by age.
 */
it("keeps the players' sort through a visit to a profile", async () => {
  const root = document.createElement("div");
  document.body.append(root);
  await act(async () => {
    mounted = await mountPageHarness(root, "players", readStyleGuideOptions(""), "en");
  });
  const view = within(root);
  const age = () => view.findByRole("columnheader", { name: "Age" }, { timeout: 10_000 });
  expect(await age()).not.toHaveAttribute("aria-sort");
  fireEvent.click(within(await age()).getByRole("button"));
  expect(await age()).toHaveAttribute("aria-sort", "descending");

  const [, firstRow] = within(view.getByRole("table")).getAllByRole("row");
  fireEvent.click(firstRow);
  await vi.waitFor(() => expect(view.queryByRole("columnheader", { name: "Age" })).toBeNull());
  fireEvent.click(view.getByRole("button", { name: "Back" }));

  expect(await age()).toHaveAttribute("aria-sort", "descending");
});
