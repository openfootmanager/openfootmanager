import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeAll, beforeEach, expect, it, vi } from "vitest";

import { i18nReady } from "../../i18n";
import { fetchPlayersPage } from "../../services/playersService";
import { sendScout } from "../../services/scoutingService";
import { useGameStore } from "../../store/gameStore";
import {
  createGameState,
  createPlayer,
  createScout,
  marketPageOf,
} from "../transfers/TransfersTab.testFixtures";
import ScoutingTab from "./ScoutingTab";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async () => []),
  isTauri: () => false,
  convertFileSrc: (path: string) => path,
}));
vi.mock("../../services/playersService", () => ({ fetchPlayersPage: vi.fn() }));
vi.mock("../../services/scoutingService", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../services/scoutingService")>()),
  sendScout: vi.fn(),
}));

const player = createPlayer({ team_id: "team-2" });
const players = [
  player,
  ...Array.from({ length: 44 }, (_, index) =>
    createPlayer({
      id: `player-${index + 2}`,
      full_name: `Player ${index + 2}`,
      team_id: "team-2",
    }),
  ),
];
const game = { ...createGameState(players), staff: [createScout()] };
const fetchPage = vi.mocked(fetchPlayersPage);
const page = (pageNumber: number, total: number) => ({
  ...marketPageOf(players.slice((pageNumber - 1) * 20, Math.min(pageNumber * 20, total)), {
    page: pageNumber,
    total,
  }),
  page_size: 20,
});
const retry = () => screen.getByRole("button", { name: "Retry" });
const next = () => screen.getByRole("button", { name: "Next page" });
const range = () => screen.getByRole("status", { name: "Find Players to Scout" });
const empty = "No players found matching your search.";

beforeAll(async () => {
  await i18nReady;
});

beforeEach(() => {
  useGameStore.getState().clearGame();
  fetchPage.mockReset();
  vi.mocked(sendScout).mockReset();
});

/**
 * Given a filtered search left on page three, when reopening it fails,
 * then Retry repeats that exact search and restores the last page.
 */
it("retries page three with the kept filters and sort", async () => {
  fetchPage.mockImplementation(async (query) => page(query.page, 45));
  const tab = <ScoutingTab gameState={game} onGameUpdate={vi.fn()} />;
  const visit = render(tab);
  fireEvent.change(screen.getByRole("spinbutton", { name: "Min age" }), {
    target: { value: "19" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Value" }));
  await screen.findByRole("button", { name: "John Smith" });
  fireEvent.click(next());
  await screen.findByRole("button", { name: "Player 21" });
  fireEvent.click(next());
  await screen.findByRole("button", { name: "Player 41" });
  visit.unmount();

  fetchPage.mockClear().mockRejectedValueOnce(new Error("Search unavailable"));
  render(tab);
  expect(await screen.findByRole("alert")).toHaveTextContent("Search unavailable");
  expect(screen.queryByText(empty)).toBeNull();
  expect(screen.queryByRole("button", { name: "Previous page" })).toBeNull();
  const kept = fetchPage.mock.calls[0][0];
  expect(kept).toMatchObject({ page: 3, age_min: 19, sort_key: "value", sort_asc: false });

  fireEvent.click(retry());

  expect(await screen.findByRole("button", { name: "Player 41" })).toBeInTheDocument();
  expect(fetchPage).toHaveBeenCalledTimes(2);
  expect(fetchPage).toHaveBeenLastCalledWith(kept);
  expect(range()).toHaveTextContent("Showing 41–45 of 45");
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.queryByRole("button", { name: "Retry" })).toBeNull();
});

/** Given a failed search inside the card, when Retry receives focus, then its ring matches the panel. */
it("gives the scouting retry a panel focus ring and the failure as its description", async () => {
  fetchPage.mockRejectedValueOnce(new Error("Search unavailable"));
  render(<ScoutingTab gameState={game} onGameUpdate={vi.fn()} />);
  const button = await screen.findByRole("button", {
    name: "Retry",
    description: "Search unavailable",
  });
  button.focus();
  expect(button).toHaveFocus();
  expect(button).toHaveClass(
    "focus:outline-hidden",
    "focus-visible:ring-focus",
    "focus-visible:ring-offset-panel",
  );
});

/** Given 45 results, when paging through them, then the range ends at the actual last player. */
it("shows the first, middle and partial last ranges", async () => {
  fetchPage.mockImplementation(async (query) => page(query.page, 45));
  render(<ScoutingTab gameState={game} onGameUpdate={vi.fn()} />);
  await screen.findByRole("button", { name: "John Smith" });
  expect(range()).toHaveTextContent("Showing 1–20 of 45");
  fireEvent.click(next());
  await waitFor(() => expect(range()).toHaveTextContent("Showing 21–40 of 45"));
  fireEvent.click(next());
  await waitFor(() => expect(range()).toHaveTextContent("Showing 41–45 of 45"));
});

/** Given a counted list, when a filter is refused, then its old rows and count stay hidden until Retry succeeds. */
it("retries a refused age filter without showing the previous results", async () => {
  fetchPage
    .mockResolvedValueOnce(page(1, 45))
    .mockRejectedValueOnce(new Error("Filter refused"))
    .mockResolvedValueOnce(page(1, 0));
  render(<ScoutingTab gameState={game} onGameUpdate={vi.fn()} />);
  await screen.findByRole("button", { name: "John Smith" });
  expect(next()).toBeEnabled();
  const age = screen.getByRole("spinbutton", { name: "Min age" });
  fireEvent.change(age, { target: { value: "35" } });

  expect(await screen.findByRole("alert")).toHaveTextContent("Filter refused");
  expect(age).toHaveValue(35);
  expect(fetchPage).toHaveBeenLastCalledWith(expect.objectContaining({ age_min: 35, page: 1 }));
  expect(screen.queryByRole("button", { name: "John Smith" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Next page" })).toBeNull();
  expect(screen.queryByRole("status", { name: "Find Players to Scout" })).toBeNull();
  expect(screen.queryByText(empty)).toBeNull();

  fireEvent.click(retry());
  expect(await screen.findByText(empty)).toBeInTheDocument();
  expect(fetchPage).toHaveBeenLastCalledWith(expect.objectContaining({ age_min: 35, page: 1 }));
  expect(screen.queryByRole("alert")).toBeNull();
});

/** Given an empty answer, when refreshing it fails, then the error replaces the empty message. */
it("hides the empty message when refreshing an empty search fails", async () => {
  fetchPage.mockResolvedValueOnce(page(1, 0)).mockRejectedValueOnce(new Error("Offline"));
  const onGameUpdate = vi.fn();
  const { rerender } = render(<ScoutingTab gameState={game} onGameUpdate={onGameUpdate} />);
  expect(await screen.findByText(empty)).toBeInTheDocument();
  rerender(<ScoutingTab gameState={{ ...game }} onGameUpdate={onGameUpdate} />);
  expect(await screen.findByRole("alert")).toHaveTextContent("Offline");
  expect(screen.queryByText(empty)).toBeNull();
});

/**
 * Given a failed refresh of a player still on screen, when sending a scout fails too,
 * then both reasons are announced and each success clears only its own error.
 */
it.each(["search", "assignment"])(
  "keeps both alerts until the %s succeeds first",
  async (first) => {
    fetchPage
      .mockResolvedValueOnce(page(1, 1))
      .mockRejectedValueOnce(new Error("Search unavailable"))
      .mockResolvedValueOnce(page(1, 1));
    let finishAssignment!: () => void;
    const assignment = new Promise<typeof game>((resolve) => {
      finishAssignment = () => resolve(game);
    });
    vi.mocked(sendScout)
      .mockRejectedValueOnce(new Error("Scout unavailable"))
      .mockReturnValueOnce(assignment);
    const onGameUpdate = vi.fn();
    const { rerender } = render(<ScoutingTab gameState={game} onGameUpdate={onGameUpdate} />);
    await screen.findByRole("button", { name: "Scout" });
    rerender(<ScoutingTab gameState={{ ...game }} onGameUpdate={onGameUpdate} />);
    expect(await screen.findByRole("alert")).toHaveTextContent("Search unavailable");
    fireEvent.click(screen.getByRole("button", { name: "Scout" }));

    await waitFor(() => expect(screen.getAllByRole("alert")).toHaveLength(2));
    expect(screen.getAllByRole("alert").map((alert) => alert.textContent)).toEqual(
      expect.arrayContaining(["Search unavailable", "Scout unavailable"]),
    );
    expect(onGameUpdate).not.toHaveBeenCalled();
    if (first === "search") {
      fireEvent.click(retry());
      await waitFor(() => expect(screen.getByRole("alert")).toHaveTextContent("Scout unavailable"));
      expect(screen.queryByRole("button", { name: "Retry" })).toBeNull();
    }

    fireEvent.click(screen.getByRole("button", { name: "Scout" }));
    expect(screen.getAllByRole("alert")).toHaveLength(first === "assignment" ? 2 : 1);
    await act(async () => {
      finishAssignment();
      await assignment;
    });
    expect(onGameUpdate).toHaveBeenCalledWith(game);
    if (first === "assignment") {
      expect(screen.getByRole("alert")).toHaveTextContent("Search unavailable");
      expect(retry()).toBeEnabled();
    } else {
      expect(screen.queryByRole("alert")).toBeNull();
    }
  },
);
