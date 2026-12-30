import { act, fireEvent, waitFor, within } from "@testing-library/react";
import { clearMocks } from "@tauri-apps/api/mocks";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import { i18nReady } from "../../i18n";
import { useGameStore } from "../../store/gameStore";
import { readStyleGuideOptions } from "../styleGuide/styleGuideOptions";
import { playersPage, playersPageQuery } from "./fixture.generated";
import { mountPageHarness } from "./mount";
import { profileCase } from "./profileCases";

/** A player on the opening page whose profile the harness can answer for. */
const PLAYER = profileCase("rival").playerId;
/** The page's players, the oldest first. */
const OLDEST_FIRST = [...playersPage.items].sort((a, b) => b.age - a.age);

/** Whether a query is the opening one sorted by age, and nothing else about it changed. */
function isByAge(query: unknown): boolean {
  const { sort_key, ...rest } = query as Record<string, unknown>;
  const { sort_key: _, ...opening } = playersPageQuery as Record<string, unknown>;
  const isSame = Object.entries(rest).every(
    ([field, value]) => JSON.stringify(value) === JSON.stringify(opening[field]),
  );
  return sort_key === "age" && isSame;
}

// The fixture answers the Players page's opening query and no profile there: this adds the same
// players by age, for that query only, and one player's profile.
vi.mock("./fixtureAnswers", async (importOriginal) => {
  const original = await importOriginal<typeof import("./fixtureAnswers")>();
  return {
    ...original,
    fixtureHandlers: ((options, language) => {
      const handlers = original.fixtureHandlers(options, language, "rival");
      return {
        ...handlers,
        get_players_page: (args) =>
          isByAge(args.query)
            ? { ...playersPage, items: OLDEST_FIRST }
            : handlers.get_players_page(args),
      };
    }) satisfies typeof original.fixtureHandlers,
  };
});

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

async function openPlayersByAge() {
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
  return { view, age };
}

/** The players' names in the order the table lists them. */
const listed = (view: ReturnType<typeof within>) =>
  within(view.getByRole("table"))
    .getAllByRole("row")
    .slice(1)
    .map((row) => row.textContent);

describe("The Players page's search on the real dashboard", () => {
  /**
   * Given the Players page sorted by age from the table's header
   * When the manager opens a player's profile and comes back
   * Then the page lists the players by age as before, and every question had an answer.
   */
  it("keeps the players' sort through a visit to a profile", async () => {
    const { view, age } = await openPlayersByAge();
    await waitFor(() => expect(listed(view)[0]).toContain(OLDEST_FIRST[0].match_name));
    const before = listed(view);
    const name = playersPage.items.find(({ id }) => id === PLAYER)?.match_name;
    if (!name) throw new Error("Expected the harness's player on the opening page");

    fireEvent.click(view.getByText(name));
    await view.findByRole("tab", { name: "Overview" });
    expect(view.queryByRole("columnheader", { name: "Age" })).toBeNull();
    fireEvent.click(view.getByRole("button", { name: /^Back$/ }));

    expect(await age()).toHaveAttribute("aria-sort", "descending");
    await waitFor(() => expect(listed(view)).toEqual(before));
    expect(window.__pageHarness?.unanswered).toEqual([]);
  });

  /**
   * Given the Players page sorted by age
   * When another career is loaded while the page is open
   * Then the page opens as it does the first time.
   */
  it("starts afresh when another career is loaded over an open list", async () => {
    const { age } = await openPlayersByAge();
    const { gameState, setGameState } = useGameStore.getState();
    if (!gameState) throw new Error("Expected an active fixture career");
    await act(async () => {
      setGameState({ ...gameState, career_token: (gameState.career_token ?? 0) + 1 });
    });
    expect(await age()).not.toHaveAttribute("aria-sort");
  });
});
