import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import { i18nReady } from "../../i18n";
import { fetchPlayersPage } from "../../services/playersService";
import { holdPlayersQuery } from "../../store/heldPlayersQueries";
import {
  createGameState,
  createPlayer,
  marketPageOf,
} from "../transfers/TransfersTab.testFixtures";
import PlayersListTab from "./PlayersListTab";
import { PLAYERS_OPENING_QUERY } from "./playersOpeningQuery";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async () => []),
  isTauri: () => false,
  convertFileSrc: (path: string) => path,
}));
vi.mock("../../services/playersService", () => ({ fetchPlayersPage: vi.fn() }));

/** Given a kept search, when opening Players fails, then Retry loads the same filtered page. */
it("retries the kept Players page without reporting zero matches", async () => {
  await i18nReady;
  const query = { ...PLAYERS_OPENING_QUERY, search: "Smith", page: 2 };
  holdPlayersQuery("players", query);
  const players = [createPlayer()];
  vi.mocked(fetchPlayersPage)
    .mockRejectedValueOnce(new Error("List unavailable"))
    .mockResolvedValueOnce(marketPageOf(players, { page: 2, total: 31 }));
  render(
    <PlayersListTab
      gameState={createGameState(players)}
      onSelectPlayer={vi.fn()}
      onSelectTeam={vi.fn()}
    />,
  );

  expect(await screen.findByRole("alert")).toHaveTextContent("List unavailable");
  expect(fetchPlayersPage).toHaveBeenNthCalledWith(1, query);
  expect(screen.queryByText("0 player(s) found")).toBeNull();
  expect(screen.queryByText("No players match your filters.")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));

  expect(await screen.findByRole("row", { name: /J\. Smith/ })).toBeInTheDocument();
  expect(fetchPlayersPage).toHaveBeenCalledTimes(2);
  expect(fetchPlayersPage).toHaveBeenLastCalledWith(query);
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.queryByRole("button", { name: "Retry" })).toBeNull();
});

/** Given two pages of players, when the second fails, then no range is shown and the pager still leads back. */
it("shows no range over the old rows when the next page fails", async () => {
  await i18nReady;
  holdPlayersQuery("players", PLAYERS_OPENING_QUERY);
  const players = [createPlayer()];
  vi.mocked(fetchPlayersPage)
    .mockReset()
    .mockResolvedValueOnce(marketPageOf(players, { total: 60 }))
    .mockRejectedValueOnce(new Error("List unavailable"))
    .mockResolvedValueOnce(marketPageOf(players, { total: 60 }));
  render(
    <PlayersListTab
      gameState={createGameState(players)}
      onSelectPlayer={vi.fn()}
      onSelectTeam={vi.fn()}
    />,
  );
  expect(await screen.findByText("1–30 of 60")).toBeInTheDocument();

  fireEvent.click(screen.getByRole("button", { name: "Next page" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("List unavailable");
  expect(screen.queryByText(/of 60/)).toBeNull();

  fireEvent.click(screen.getByRole("button", { name: "Previous page" }));
  expect(await screen.findByText("1–30 of 60")).toBeInTheDocument();
});
