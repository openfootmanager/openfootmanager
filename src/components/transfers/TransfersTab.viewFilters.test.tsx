import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { createInstance } from "i18next";
import en from "../../i18n/locales/en.json";
import TransfersTab from "./TransfersTab";
import { invoke } from "@tauri-apps/api/core";
import type { PlayersPageQuery } from "../../services/playersService";
import type { PlayerData } from "../../store/gameStore";
import { DEFAULT_CURRENCY, useSettingsStore } from "../../store/settingsStore";
import {
  createGameState,
  createPlayer,
  marketPageOf,
  playersOfScope,
} from "./TransfersTab.testFixtures";

const translations = createInstance();
await translations.init({
  lng: "en",
  resources: { en: { translation: en } },
  interpolation: { escapeValue: false },
});
vi.mock("react-i18next", async (importOriginal) => ({
  ...(await importOriginal<typeof import("react-i18next")>()),
  useTranslation: () => ({ t: translations.t.bind(translations), i18n: translations }),
}));
vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: vi.fn((path: string) => path),
  invoke: vi.fn(),
  isTauri: vi.fn(() => false),
}));

const ownListed = createPlayer({
  id: "own-listed",
  full_name: "Own Listed",
  transfer_listed: true,
});
const bidFor = createPlayer({ id: "bid-for", full_name: "Bid For", team_id: "team-2" });
const onMarket = createPlayer({
  id: "on-market",
  full_name: "On Market",
  team_id: "team-2",
  transfer_listed: true,
});

// What the backend answers each list with, whatever the filters say: these tests are about the
// question the screen asks and what it does with the answer, not about the rules (those are Rust's).
let answers: { market: PlayerData[]; user_listed: PlayerData[]; with_offers: PlayerData[] };

const pagesAsked = (): PlayersPageQuery[] =>
  vi
    .mocked(invoke)
    .mock.calls.filter(([command]) => command === "get_players_page")
    .map(([, payload]) => (payload as { query: PlayersPageQuery }).query);

const lastAsked = () => pagesAsked().slice(-1)[0];

beforeEach(() => {
  answers = { market: [onMarket], user_listed: [ownListed], with_offers: [bidFor] };
  vi.mocked(invoke).mockReset();
  vi.mocked(invoke).mockImplementation(async (command: string, payload?: unknown) =>
    command === "get_players_page" ? marketPageOf(playersOfScope(payload, answers)) : {},
  );
});

afterEach(() => useSettingsStore.setState({ currency: DEFAULT_CURRENCY }));

const renderCentre = () =>
  render(
    <TransfersTab
      gameState={createGameState([ownListed, bidFor, onMarket])}
      onSelectPlayer={vi.fn()}
      onSelectTeam={vi.fn()}
      onGameUpdate={vi.fn()}
    />,
  );

const searchBox = () => screen.getByPlaceholderText("Search by name or nationality...");

/**
 * Given the transfer centre
 * When the user opens My Transfer List and searches
 * Then the list is the backend's user-listed page for that search, with the shared filter
 *      controls, and not the market's "Within budget" chip.
 */
it("filters the club's own transfer list through the backend", async () => {
  renderCentre();
  fireEvent.click(screen.getByRole("button", { name: /my transfer list/i }));
  expect(await screen.findByText("Own Listed")).toBeInTheDocument();

  fireEvent.change(searchBox(), { target: { value: "own" } });

  await waitFor(() =>
    expect(lastAsked()).toMatchObject({ scope: "user_listed", status: "all", search: "own" }),
  );
  expect(screen.queryByRole("button", { name: "Within budget" })).not.toBeInTheDocument();
});

/**
 * Given the transfer centre
 * When the user opens Offers and narrows to loans
 * Then the backend is asked for the with-offers page with that status.
 */
it("filters the offers through the backend", async () => {
  renderCentre();
  fireEvent.click(screen.getByRole("button", { name: /offers/i }));
  expect(await screen.findByText("Bid For")).toBeInTheDocument();

  fireEvent.click(screen.getByRole("button", { name: /^Loan/ }));

  await waitFor(() => expect(lastAsked()).toMatchObject({ scope: "with_offers", status: "loan" }));
});

/**
 * Given a search typed on the market and another on the club's list
 * When the user moves between the views
 * Then each view finds its own search as it was left.
 */
it("keeps each view's filters when the user comes back to it", async () => {
  renderCentre();
  fireEvent.change(searchBox(), { target: { value: "market-search" } });
  fireEvent.click(screen.getByRole("button", { name: /my transfer list/i }));
  expect(await screen.findByText("Own Listed")).toBeInTheDocument();
  expect(searchBox()).toHaveValue("");
  fireEvent.change(searchBox(), { target: { value: "list-search" } });

  fireEvent.click(screen.getByRole("button", { name: /^players/i }));
  await waitFor(() => expect(searchBox()).toHaveValue("market-search"));
  expect(await screen.findByText("On Market")).toBeInTheDocument();
  expect(lastAsked()).toMatchObject({ scope: "market", search: "market-search" });

  fireEvent.click(screen.getByRole("button", { name: /my transfer list/i }));
  await waitFor(() => expect(searchBox()).toHaveValue("list-search"));
});

/**
 * Given the user opens a view whose list has not arrived yet
 * When the previous view's rows are still the last page received
 * Then they are not shown under the new view.
 */
it("does not show the market's rows under another view while its page is on the way", async () => {
  renderCentre();
  expect(await screen.findByText("On Market")).toBeInTheDocument();
  vi.mocked(invoke).mockImplementation(() => new Promise(() => {}) as ReturnType<typeof invoke>);

  fireEvent.click(screen.getByRole("button", { name: /offers/i }));

  expect(screen.queryByText("On Market")).not.toBeInTheDocument();
});

/**
 * Given a filter that leaves nothing on the club's list
 * When the list is empty
 * Then it says nothing matches rather than that no player is listed.
 */
it("says nothing matches, not that nothing is listed, when a filter empties the list", async () => {
  renderCentre();
  fireEvent.click(screen.getByRole("button", { name: /my transfer list/i }));
  expect(await screen.findByText("Own Listed")).toBeInTheDocument();
  answers.user_listed = [];

  fireEvent.change(searchBox(), { target: { value: "nobody" } });

  expect(await screen.findByText("No players match your filters.")).toBeInTheDocument();
  expect(screen.queryByText(en.transfers.noPlayersListed)).not.toBeInTheDocument();
});

const valueBox = (name: string) => screen.getByRole("spinbutton", { name });

/**
 * Given a player who reads amounts in pounds
 * When a least and a greatest value are typed on the market
 * Then the backend is asked for the market between the two in euros, on the first page.
 */
it("asks the backend for the market between the values typed", async () => {
  useSettingsStore.setState({ currency: { code: "GBP", symbol: "£", exchange_rate: 0.86 } });
  renderCentre();

  fireEvent.change(valueBox("Min value (£)"), { target: { value: "1290000" } });
  fireEvent.change(valueBox("Max value (£)"), { target: { value: "2580000" } });

  await waitFor(() =>
    expect(lastAsked()).toMatchObject({
      scope: "market",
      value_min: 1_500_000,
      value_max: 3_000_000,
      page: 1,
    }),
  );
});

/**
 * Given a value range as the only filter on the club's list
 * When it leaves nobody
 * Then the list says nothing matches: the value counts as a filter like the others.
 */
it.each(["Min value (€)", "Max value (€)"])(
  "says nothing matches when %s alone empties the list",
  async (box) => {
    renderCentre();
    fireEvent.click(screen.getByRole("button", { name: /my transfer list/i }));
    expect(await screen.findByText("Own Listed")).toBeInTheDocument();
    answers.user_listed = [];

    fireEvent.change(valueBox(box), { target: { value: "5" } });

    expect(await screen.findByText("No players match your filters.")).toBeInTheDocument();
    expect(screen.queryByText(en.transfers.noPlayersListed)).not.toBeInTheDocument();
  },
);

/**
 * Given a greatest value typed on the market
 * When the user looks at the club's list and comes back
 * Then the club's list had none, and the market has it as it was left.
 */
it("keeps the market's value range when the user comes back to it", async () => {
  renderCentre();
  fireEvent.change(valueBox("Max value (€)"), { target: { value: "3000000" } });
  fireEvent.click(screen.getByRole("button", { name: /my transfer list/i }));
  expect(await screen.findByText("Own Listed")).toBeInTheDocument();
  expect(valueBox("Max value (€)")).toHaveValue(null);

  fireEvent.click(screen.getByRole("button", { name: /^players/i }));

  await waitFor(() => expect(valueBox("Max value (€)")).toHaveValue(3_000_000));
  expect(lastAsked()).toMatchObject({ scope: "market", value_max: 3_000_000 });
});

/**
 * Given the backend counted the market's players by status
 * When the market is shown
 * Then each status chip shows the backend's number, and the chips count what the other filters
 *      leave rather than a number of their own.
 */
it("shows the backend's count on each status chip", async () => {
  vi.mocked(invoke).mockImplementation(async (command: string) =>
    command === "get_players_page"
      ? marketPageOf([onMarket], {
          statusCounts: { all: 31, transfer: 12, loan: 7, free_agent: 5, available: 24 },
        })
      : {},
  );
  renderCentre();

  expect(await screen.findByRole("button", { name: "All (24)" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: /^Transfer \(12\)/ })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: /^Loan \(7\)/ })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: /^Free agent \(5\)/i })).toBeInTheDocument();
});

/** Given a transfer view, when its first request fails, then Retry asks for that view and shows its rows. */
it.each([
  { scope: "market", tab: /^players/i, row: /On Market/, empty: en.transfers.noAvailablePlayers },
  {
    scope: "user_listed",
    tab: /my transfer list/i,
    row: /Own Listed/,
    empty: en.transfers.noPlayersListed,
  },
  { scope: "with_offers", tab: /offers/i, row: /Bid For/, empty: en.transfers.noOffers },
])("retries a failed first request for $scope", async ({ scope, tab, row, empty }) => {
  let refused = true;
  vi.mocked(invoke).mockImplementation(async (command, payload) => {
    if (command !== "get_players_page") return {};
    const { query } = payload as { query: PlayersPageQuery };
    if (query.scope === scope && refused) throw new Error("List unavailable");
    return marketPageOf(playersOfScope(payload, answers));
  });
  renderCentre();
  if (scope !== "market") {
    await screen.findByRole("row", { name: /On Market/ });
    fireEvent.click(screen.getByRole("button", { name: tab }));
  }

  expect(await screen.findByRole("alert")).toHaveTextContent("List unavailable");
  expect(screen.queryByText("0 result(s)")).toBeNull();
  expect(screen.queryByText(empty)).toBeNull();
  const failed = lastAsked();
  expect(failed.scope).toBe(scope);
  refused = false;
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));

  expect(await screen.findByRole("row", { name: row })).toBeInTheDocument();
  expect(lastAsked()).toEqual(failed);
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.queryByRole("button", { name: "Retry" })).toBeNull();
});

/** Given a failed market request, when Offers is still loading, then the market's failure stays off Offers. */
it("does not carry a failed market search into Offers", async () => {
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command === "get_players_page") throw new Error("Market unavailable");
    return {};
  });
  renderCentre();
  expect(await screen.findByRole("alert")).toHaveTextContent("Market unavailable");
  vi.mocked(invoke).mockImplementation(() => new Promise(() => {}) as ReturnType<typeof invoke>);

  fireEvent.click(screen.getByRole("button", { name: /offers/i }));

  expect(lastAsked().scope).toBe("with_offers");
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.queryByRole("button", { name: "Retry" })).toBeNull();
});

/** Given two pages of the market, when the second fails, then no range is shown and the pager still leads back. */
it("shows no range over the old rows when the market's next page fails", async () => {
  vi.mocked(invoke).mockImplementation(async (command, payload) => {
    if (command !== "get_players_page") return {};
    const { query } = payload as { query: PlayersPageQuery };
    if (query.page === 2) throw new Error("List unavailable");
    return marketPageOf(playersOfScope(payload, answers), { total: 60 });
  });
  renderCentre();
  expect(await screen.findByText("1–30 of 60")).toBeInTheDocument();

  fireEvent.click(screen.getByRole("button", { name: "Next page" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("List unavailable");
  expect(screen.queryByText(/of 60/)).toBeNull();

  fireEvent.click(screen.getByRole("button", { name: "Previous page" }));
  expect(await screen.findByText("1–30 of 60")).toBeInTheDocument();
});
