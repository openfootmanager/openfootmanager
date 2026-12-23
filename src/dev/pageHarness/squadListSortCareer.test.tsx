import { act, fireEvent, waitFor, within } from "@testing-library/react";
import { clearMocks } from "@tauri-apps/api/mocks";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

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

async function openSquad() {
  const root = document.createElement("div");
  document.body.append(root);
  await act(async () => {
    mounted = await mountPageHarness(root, "squad", readStyleGuideOptions(""), "en");
  });
  const view = within(root);
  // Longer than the default second: the page mounts first, and a loaded runner can be slower.
  await view.findByRole("button", { name: "All positions" }, { timeout: 10_000 });
  // The roster's own column headers: the header of the sorted column carries `aria-sort`.
  const header = (name: string) => view.getByRole("columnheader", { name });
  return { view, header };
}

/**
 * The first listed player's button that opens the profile, found by its accessible name: the
 * name is the one its row's own "Player actions for ..." button carries.
 */
function firstPlayerButton(view: ReturnType<typeof within>) {
  const [, firstRow] = within(view.getByRole("table")).getAllByRole("row");
  const actions = within(firstRow).getByRole("button", { name: /^Player actions for / });
  const name = actions.getAttribute("aria-label")?.replace(/^Player actions for /, "");
  if (!name) throw new Error("Expected the first row to name its player");
  return within(firstRow).getByRole("button", { name });
}

/** Sorts the open roster by OVR (its first click sorts high to low). */
async function sortByOvr(squad: Awaited<ReturnType<typeof openSquad>>) {
  fireEvent.click(within(squad.header("OVR")).getByRole("button", { name: "OVR" }));
  await waitFor(() => expect(squad.header("OVR")).toHaveAttribute("aria-sort", "descending"));
}

describe("Squad sort across profiles and careers", () => {
  /**
   * Given the Squad roster is sorted by OVR
   * When the manager visits a player's profile and goes back
   * Then the roster is still sorted by OVR.
   */
  it("keeps the squad sort when returning from a player profile", async () => {
    const squad = await openSquad();
    await sortByOvr(squad);

    fireEvent.click(firstPlayerButton(squad.view));
    await squad.view.findByRole("tab", { name: "Overview" });
    fireEvent.click(squad.view.getByRole("button", { name: /^Back$/ }));

    await waitFor(() => expect(squad.header("OVR")).toHaveAttribute("aria-sort", "descending"));
    expect(squad.header("Pos")).not.toHaveAttribute("aria-sort");
  });

  /**
   * Given the Squad roster is sorted by OVR
   * When a different career is installed
   * Then Squad sorts by position again, as it opens with default filters (the sort belongs to the
   *      career it was chosen in, like the filters).
   */
  it("starts with the default squad sort for a different active career", async () => {
    const squad = await openSquad();
    expect(squad.header("Pos")).toHaveAttribute("aria-sort", "ascending");
    await sortByOvr(squad);

    const store = useGameStore.getState();
    if (!store.gameState) throw new Error("Expected an active fixture career");
    const gameState = store.gameState;
    await act(async () => {
      store.setGameState({ ...gameState, career_token: (gameState.career_token ?? 0) + 1 });
    });

    expect(squad.header("Pos")).toHaveAttribute("aria-sort", "ascending");
    expect(squad.header("OVR")).not.toHaveAttribute("aria-sort");
  });
});
