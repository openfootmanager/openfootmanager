import { invoke } from "@tauri-apps/api/core";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { DEFAULT_CURRENCY, useSettingsStore } from "../store/settingsStore";
import { fetchPlayersPage, type PlayersPageQuery } from "./playersService";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const OPEN_QUERY: PlayersPageQuery = {
  search: null,
  position: null,
  positions: [],
  age_min: null,
  age_max: null,
  ovr_min: null,
  ovr_max: null,
  value_min: null,
  value_max: null,
  in_budget: false,
  scope: "all",
  team_id: null,
  status: "all",
  sort_key: "ovr",
  sort_asc: false,
  page: 1,
  page_size: 30,
};

beforeEach(() => {
  vi.mocked(invoke).mockReset();
  useSettingsStore.setState({ currency: { code: "GBP", symbol: "£", exchange_rate: 0.86 } });
});
afterEach(() => useSettingsStore.setState({ currency: DEFAULT_CURRENCY }));

/**
 * Given a player who reads amounts in pounds, and a least and a greatest value in them
 * When the page is asked for
 * Then the backend gets both in euros, the currency it stores, and the query keeps the pounds.
 */
it("asks for both value bounds in the stored currency", async () => {
  const query = { ...OPEN_QUERY, value_min: 1_290_000, value_max: 2_580_000 };

  await fetchPlayersPage(query);

  expect(invoke).toHaveBeenCalledWith("get_players_page", {
    query: { ...OPEN_QUERY, value_min: 1_500_000, value_max: 3_000_000 },
  });
  expect(query).toMatchObject({ value_min: 1_290_000, value_max: 2_580_000 });
});

/**
 * Given a query with no value bound
 * When the page is asked for
 * Then none is sent: a bound of nothing would be a bound of zero.
 */
it("sends no value bound when none is set", async () => {
  await fetchPlayersPage(OPEN_QUERY);

  expect(invoke).toHaveBeenCalledWith("get_players_page", { query: OPEN_QUERY });
});
