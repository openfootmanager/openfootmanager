import { invoke } from "@tauri-apps/api/core";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, expect, it, vi } from "vitest";

import { i18nReady } from "../../i18n";
import type { PlayersPageQuery } from "../../services/playersService";
import { useGameStore } from "../../store/gameStore";
import { DEFAULT_CURRENCY, useSettingsStore } from "../../store/settingsStore";
import {
  createGameState,
  createPlayer,
  marketPageOf,
} from "../transfers/TransfersTab.testFixtures";
import PlayersListTab from "./PlayersListTab";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
  isTauri: () => false,
  convertFileSrc: (path: string) => path,
}));

const players = [createPlayer()];
const openPlayers = () =>
  render(
    <PlayersListTab
      gameState={createGameState(players)}
      onSelectPlayer={vi.fn()}
      onSelectTeam={vi.fn()}
    />,
  );
const leastValue = () => screen.getByRole("spinbutton", { name: "Min value ($)" });
const lastAsked = () =>
  vi
    .mocked(invoke)
    .mock.calls.filter(([command]) => command === "get_players_page")
    .map(([, payload]) => (payload as { query: PlayersPageQuery }).query)
    .pop();

beforeAll(async () => {
  await i18nReady;
});

beforeEach(() => {
  // Each test is a career of its own: what a list was asked is kept with the career.
  useGameStore.getState().clearGame();
  useSettingsStore.setState({ currency: { code: "USD", symbol: "$", exchange_rate: 1.08 } });
  vi.mocked(invoke).mockReset();
  vi.mocked(invoke).mockImplementation(async (command) =>
    command === "get_players_page" ? marketPageOf(players) : [],
  );
});
afterEach(() => useSettingsStore.setState({ currency: DEFAULT_CURRENCY }));

/**
 * Given a player who reads amounts in dollars
 * When a least value is typed in the directory's filters
 * Then the backend is asked for it in euros, and the box still reads what was typed: 7,000,000
 *      dollars taken to euros and back would be 6,999,999.
 */
it("asks the backend for the least value typed, and leaves the figure as typed", async () => {
  openPlayers();

  fireEvent.change(leastValue(), { target: { value: "7000000" } });

  await waitFor(() => expect(lastAsked()).toMatchObject({ value_min: 6_481_481, page: 1 }));
  expect(leastValue()).toHaveValue(7_000_000);
});

/**
 * Given a least value typed in the directory
 * When the manager leaves the page and comes back
 * Then the figure is in its box and the list is asked for with it.
 */
it("keeps the value range when the directory is opened again", async () => {
  const visit = openPlayers();
  fireEvent.change(leastValue(), { target: { value: "7000000" } });
  await waitFor(() => expect(lastAsked()).toMatchObject({ value_min: 6_481_481 }));
  visit.unmount();
  vi.mocked(invoke).mockClear();

  openPlayers();

  expect(leastValue()).toHaveValue(7_000_000);
  await waitFor(() => expect(lastAsked()).toMatchObject({ value_min: 6_481_481 }));
});
