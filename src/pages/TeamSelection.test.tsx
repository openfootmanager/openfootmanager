import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { showError } from "../lib/errorDialog";
import type { GameStateData, LeagueData } from "../store/gameStore";
import { useGameStore } from "../store/gameStore";
import type { MissedDaysProgress } from "../store/generated/MissedDaysProgress";
import { boardPreview } from "../test-utils/boardPreview";
import { createPlayer, createTeam } from "../test-utils/factories";
import { row } from "../test-utils/finalTableFixtures";
import type { FakeChannel } from "../test-utils/tauriChannel";
import { i18nReady } from "../i18n";
import { ThemeProvider } from "../context/ThemeContext";
import TeamSelection from "./TeamSelection";

vi.mock("@tauri-apps/api/core", async () => {
  const { FakeChannel } = await import("../test-utils/tauriChannel");
  return { invoke: vi.fn(), Channel: FakeChannel };
});
vi.mock("../lib/errorDialog", () => ({ showError: vi.fn() }));

const navigate = vi.hoisted(() => vi.fn());

vi.mock("react-router-dom", () => ({
  useNavigate: () => navigate,
}));

vi.mock("../hooks/useRatingTiers", async () => {
  const { cannedRatingTiersModule } = await import("../test-utils/ratingTiers");
  return cannedRatingTiersModule();
});

vi.mock("../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../test-utils/positionTable");
  return cannedPositionsModule();
});

vi.mock("../services/portraitService", () => ({
  prewarmManagerSquadPortraits: vi.fn(),
}));

vi.mock("../store/gameStore", () => ({ useGameStore: vi.fn() }));

// One `t` for every render, as react-i18next gives: a fresh function each time would make anything
// memoised on it (the derived regions) a new value on every render.
const translate = vi.hoisted(
  () => (key: string, params?: Record<string, string | number>) =>
    params?.defaultValue !== undefined
      ? String(params.defaultValue)
      : key === "common.dayOfTotal"
        ? `${key} ${params?.played}/${params?.total}`
        : key === "teamSelect.failedToSelectTeam"
          ? `${key} ${params?.error}`
          : key === "teamSelect.scope.clubs"
            ? `${key} ${params?.clubs}`
            : key === "teamSelect.scope.simulate"
              ? `${key} ${params?.name}`
              : key,
);
const i18nState = vi.hoisted(() => ({ language: "en" }));

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => {} },
  useTranslation: () => ({ t: translate, i18n: i18nState }),
}));

// jsdom doesn't implement matchMedia, which ThemeProvider reads on mount.
Object.defineProperty(window, "matchMedia", {
  writable: true,
  value: vi.fn().mockImplementation((query: string) => ({
    matches: query === "(prefers-color-scheme: dark)",
    media: query,
    onchange: null,
    addListener: vi.fn(),
    removeListener: vi.fn(),
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
    dispatchEvent: vi.fn(),
  })),
});

/** The backend's facts for team-1 (`get_team_selection_ratings`). */
const CLUB_FACTS = {
  team_id: "team-1",
  club_ovr: 70,
  players: [],
  stadium_name: "Ground",
  stadium_capacity: 20_000,
  transfer_budget: 5_000_000,
  weekly_wage_budget: 100_000,
  balance: 1_000_000,
  colors: { primary: "#112233", secondary: "#ffffff" },
  founded_year: 1900,
  competitions: [],
  key_players: [],
  reputation_key: "teamSelect.repAverage",
  opening_expectation: {
    target_position: 10,
    points_floor: 47,
    label_key: "teamSelect.expectations.midTable",
  },
};

function league(overrides: Partial<LeagueData> = {}): LeagueData {
  return {
    id: "epl",
    name: "Premier League",
    season: 2025,
    scope: "Domestic",
    kind: "League",
    region_id: "europe",
    needed_region_ids: ["europe"],
    country_id: "GB",
    participant_ids: ["team-1"],
    priority: 1,
    fixtures: [],
    standings: [],
    ...overrides,
  };
}

function buildGameState(): GameStateData {
  return {
    teams: [
      createTeam({ id: "team-1", name: "Alpha FC", short_name: "ALP", country: "GB" }),
      createTeam({ id: "team-2", name: "Bravo Town", short_name: "BRV", country: "GB" }),
    ],
    players: [createPlayer({ id: "p1", team_id: "team-1" })],
    competitions: [league({ participant_ids: ["team-1", "team-2"] })],
    league: null,
    clock: { current_date: "2026-07-01", start_date: "2026-07-01" },
    manager: { first_name: "Sam", last_name: "Boss" },
  } as unknown as GameStateData;
}

/** The page's header bar: a plain lookup, as it is the only `header` the screen draws. */
function pageHeader(): HTMLElement {
  const header = document.querySelector("header");
  if (!header) throw new Error("the page has no header");
  return header;
}

function renderPage() {
  render(
    <ThemeProvider>
      <TeamSelection />
    </ThemeProvider>,
  );
}

function renderCardiffWorld({ teams = [], ...world }: Partial<GameStateData>) {
  const gameState = {
    ...buildGameState(),
    players: [],
    teams: [createTeam({ id: "cardiff", name: "Cardiff", country: "WAL" }), ...teams],
    ...world,
  };
  vi.mocked(useGameStore).mockReturnValue({
    gameState,
    setGameState: vi.fn(),
    setGameActive: vi.fn(),
  } as unknown as ReturnType<typeof useGameStore>);
  renderPage();
}

/** What the screen sent with `select_team`. */
interface CareerRequest {
  teamId: string;
  onProgress: FakeChannel<MissedDaysProgress>;
}

function careerRequest(): CareerRequest {
  const call = vi.mocked(invoke).mock.calls.find(([command]) => command === "select_team");
  if (!call) throw new Error("no career was asked for");
  return call[1] as unknown as CareerRequest;
}

/**
 * Chooses Alpha FC and presses the header's Manage, with a backend that has not answered. The test
 * plays the backend: `playDays` reports missed days, `open` answers with the career's game and
 * `refuse` fails the request.
 */
async function startCareer() {
  let open: (game: GameStateData) => void = () => {};
  let refuse: (error: string) => void = () => {};
  vi.mocked(invoke).mockImplementation(async (command) =>
    command === "select_team"
      ? await new Promise<GameStateData>((resolve, reject) => {
          open = resolve;
          refuse = reject;
        })
      : command === "get_team_selection_ratings"
        ? { clubs: [CLUB_FACTS] }
        : undefined,
  );
  renderPage();
  fireEvent.click(screen.getByRole("button", { name: "Alpha FC" }));
  fireEvent.click(within(pageHeader()).getByRole("button", { name: "teamSelect.manage" }));
  await waitFor(() =>
    expect(screen.getAllByRole("button", { name: "teamSelect.confirming" })).toHaveLength(2),
  );
  const { onProgress } = careerRequest();
  return {
    playDays: (progress: MissedDaysProgress) => act(() => onProgress.onmessage(progress)),
    open: (game: GameStateData) => act(async () => open(game)),
    refuse: (error: string) => act(async () => refuse(error)),
  };
}

async function openPackageChoices() {
  const home = league({ id: "home", name: "League A" });
  const gameState = buildGameState();
  gameState.competitions = [
    home,
    league({
      id: "east",
      name: "League B",
      participant_ids: ["east-a", "east-b"],
      country_id: "JP",
      region_id: "asia",
      needed_region_ids: ["asia"],
    }),
    league({
      id: "south",
      name: "League C",
      participant_ids: ["south-a", "south-b"],
      country_id: "NG",
      region_id: "africa",
      needed_region_ids: ["africa"],
    }),
  ];
  gameState.followed_region_ids = ["africa", "asia"];
  gameState.followed_competition_ids = ["east"];
  vi.mocked(useGameStore).mockReturnValue({
    gameState,
    setGameState: vi.fn(),
    setGameActive: vi.fn(),
  } as unknown as ReturnType<typeof useGameStore>);
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command === "get_team_selection_ratings") {
      return { clubs: [{ ...CLUB_FACTS, competitions: [home] }] };
    }
    if (command === "select_team") return new Promise<never>(() => {});
    return null;
  });
  renderPage();
  fireEvent.click(screen.getByRole("button", { name: "Alpha FC" }));
  const settings = screen.getByRole("button", { name: "teamSelect.simulation" });
  await waitFor(() => expect(settings).toBeEnabled());
  fireEvent.click(settings);
  return within(screen.getByRole("dialog", { name: "teamSelect.scope.title" }));
}

describe("TeamSelection", () => {
  beforeEach(() => {
    vi.mocked(invoke).mockReset();
    navigate.mockReset();
    vi.mocked(useGameStore).mockReturnValue({
      gameState: buildGameState(),
      setGameState: vi.fn(),
      setGameActive: vi.fn(),
    } as unknown as ReturnType<typeof useGameStore>);
  });

  /**
   * Given a suggested league and an extra region, when a club is chosen,
   * then both suggestions are ticked, the club is locked on and the other league is available.
   */
  it("shows the package choices beside the chosen club and leaves other leagues unticked", async () => {
    const dialog = await openPackageChoices();
    const home = dialog.getByRole("checkbox", { name: "teamSelect.scope.simulate League A" });
    expect(home).toBeChecked();
    expect(home).toBeDisabled();
    const homeRegion = dialog.getByRole("switch", { name: "Europe" });
    expect(homeRegion).toBeChecked();
    expect(homeRegion).toBeDisabled();
    expect(dialog.getByRole("switch", { name: "Asia" })).toBeChecked();
    expect(dialog.getByRole("switch", { name: "Africa" })).toBeChecked();
    expect(
      dialog.getByRole("checkbox", { name: "teamSelect.scope.simulate League B" }),
    ).toBeChecked();
    const other = dialog.getByRole("checkbox", { name: "teamSelect.scope.simulate League C" });
    expect(other).not.toBeChecked();
    expect(other).toBeEnabled();
  });

  /**
   * Given a suggested league, when the player replaces it and applies the settings,
   * then the career starts with the new league and the chosen club's own.
   */
  it("sends the changed ticks when the player replaces a suggested league", async () => {
    const dialog = await openPackageChoices();
    fireEvent.click(dialog.getByRole("checkbox", { name: "teamSelect.scope.simulate League B" }));
    fireEvent.click(dialog.getByRole("checkbox", { name: "teamSelect.scope.simulate League C" }));
    fireEvent.click(dialog.getByRole("button", { name: "teamSelect.scope.apply" }));
    const card = screen.getByRole("complementary", { name: "teamSelect.card.label" });
    fireEvent.click(within(card).getByRole("button", { name: "teamSelect.manage" }));

    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("select_team", {
        teamId: "team-1",
        followedRegionIds: ["africa", "asia", "europe"],
        followedCompetitionIds: ["home", "south"],
        onProgress: expect.anything(),
      }),
    );
  });

  /**
   * Given only Wales declares a region, when England is opened,
   * then Cardiff can still be chosen in its English league.
   */
  it("keeps Cardiff under England when only Wales declares a region", () => {
    renderCardiffWorld({
      teams: [createTeam({ id: "bangor", name: "Bangor", country: "WAL" })],
      competitions: [
        league({
          country_id: "ENG",
          region_id: null,
          needed_region_ids: [],
          participant_ids: ["cardiff"],
        }),
        league({ id: "wal", name: "Cymru", country_id: "WAL", participant_ids: ["bangor"] }),
      ],
    });

    fireEvent.click(screen.getByRole("button", { name: "England" }));
    fireEvent.click(screen.getByRole("button", { name: "Cardiff" }));

    expect(screen.getByRole("button", { name: "Cardiff" })).toHaveAttribute("aria-pressed", "true");
  });

  /**
   * Given an English league with only standings, when England is opened,
   * then Cardiff is listed alongside London even without a Welsh league.
   */
  it("lists Cardiff in the English league from its standings alone", () => {
    renderCardiffWorld({
      teams: [createTeam({ id: "london", name: "London", country: "ENG" })],
      competitions: [],
      league: league({
        country_id: "ENG",
        participant_ids: [],
        standings: [row("london", 2), row("cardiff", 0)],
      }),
    });

    fireEvent.click(screen.getByRole("button", { name: "England" }));

    expect(screen.getByRole("button", { name: "Cardiff" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "London" })).toBeEnabled();
  });

  /**
   * Given an exported world following only Spain
   * When Cardiff is chosen under England, and the settings are applied as they stand
   * Then its league joins Spain's in the settings, locked on, and the career follows both.
   */
  it("follows Cardiff's English league beside the Spanish one the world followed", async () => {
    const english = league({ country_id: "ENG", participant_ids: ["cardiff"] });
    const cardiff = { ...CLUB_FACTS, team_id: "cardiff", competitions: [english] };
    vi.mocked(invoke).mockImplementation(async (command) => {
      if (command === "get_team_selection_ratings") return { clubs: [cardiff] };
      if (command === "select_team") return new Promise<never>(() => {});
      return null;
    });
    renderCardiffWorld({
      teams: [createTeam({ id: "madrid", name: "Madrid", country: "ES" })],
      competitions: [
        league({ id: "es", name: "Liga", country_id: "ES", participant_ids: ["madrid"] }),
        english,
      ],
      followed_competition_ids: ["es"],
    });

    fireEvent.click(screen.getByRole("button", { name: "England" }));
    const leagueTable = screen.getByRole("region", { name: /Premier League/ });
    fireEvent.click(within(leagueTable).getByRole("button", { name: "Cardiff" }));
    const settings = screen.getByRole("button", { name: "teamSelect.simulation" });
    await waitFor(() => expect(settings).toBeEnabled());
    fireEvent.click(settings);

    const dialog = screen.getByRole("dialog", { name: "teamSelect.scope.title" });
    expect(dialog).toHaveTextContent("teamSelect.scope.clubs 2");
    const spanishBox = within(dialog).getByRole("checkbox", {
      name: "teamSelect.scope.simulate Liga",
    });
    const englishBox = within(dialog).getByRole("checkbox", {
      name: "teamSelect.scope.simulate Premier League",
    });
    expect(spanishBox).toBeChecked();
    expect(spanishBox).toBeEnabled();
    expect(englishBox).toBeChecked();
    expect(englishBox).toBeDisabled();
    fireEvent.click(within(dialog).getByRole("button", { name: "teamSelect.scope.apply" }));
    const card = screen.getByRole("complementary", { name: "teamSelect.card.label" });
    fireEvent.click(within(card).getByRole("button", { name: "teamSelect.manage" }));

    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("select_team", {
        teamId: "cardiff",
        followedRegionIds: ["europe"],
        followedCompetitionIds: ["es", "epl"],
        onProgress: expect.anything(),
      }),
    );
  });

  /**
   * Given a world with two clubs in one league
   * When the screen opens
   * Then the steps, the country and league rail and the clubs' table are drawn; no club is chosen,
   *      so the card says so and Manage is disabled; and the simulation dialog is closed.
   */
  it("opens with no club chosen and Manage disabled", () => {
    renderPage();

    expect(screen.getByRole("heading", { level: 1, name: "teamSelect.title" })).toBeInTheDocument();
    expect(screen.getByRole("list", { name: "teamSelect.steps.label" })).toBeInTheDocument();
    expect(screen.getByRole("navigation", { name: "teamSelect.rail.label" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Alpha FC" })).toHaveAttribute(
      "aria-pressed",
      "false",
    );
    expect(screen.getByRole("button", { name: "Bravo Town" })).toBeInTheDocument();

    expect(screen.getByRole("button", { name: "teamSelect.manageNone" })).toBeDisabled();
    // A disabled button says why: no club is chosen yet.
    expect(
      screen.getByRole("button", { name: "teamSelect.manageNone" }),
    ).toHaveAccessibleDescription("teamSelect.card.emptyTitle");
    const card = screen.getByRole("complementary", { name: "teamSelect.card.label" });
    expect(within(card).getByText("teamSelect.card.emptyTitle")).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  /**
   * Given the screen with no club chosen
   * When a club is pressed in the table
   * Then Manage names that club and is enabled, and the chosen-club card shows it.
   */
  it("enables Manage and shows the card once a club is chosen", () => {
    renderPage();

    fireEvent.click(screen.getByRole("button", { name: "Alpha FC" }));

    expect(screen.getByRole("button", { name: "Alpha FC" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(within(pageHeader()).getByRole("button", { name: "teamSelect.manage" })).toBeEnabled();
    const card = screen.getByRole("complementary", { name: "teamSelect.card.label" });
    expect(within(card).getByRole("heading", { name: "Alpha FC" })).toBeInTheDocument();
    expect(within(card).queryByText("teamSelect.card.emptyTitle")).toBeNull();
  });

  /**
   * Given a club whose key player is 33 to the backend, whatever his birth date and the game's say
   * When the club is chosen
   * Then its card gives him as 33
   */
  it("shows a key player's age as the backend sends it", async () => {
    const game = buildGameState();
    game.players = [createPlayer({ id: "p1", team_id: "team-1", age: 33 })];
    vi.mocked(useGameStore).mockReturnValue({
      gameState: game,
      setGameState: vi.fn(),
      setGameActive: vi.fn(),
    } as unknown as ReturnType<typeof useGameStore>);
    const key_players = [{ player_id: "p1", name: "Ada Key", position: "Forward", ovr: 80 }];
    vi.mocked(invoke).mockImplementation(async (command) =>
      command === "get_team_selection_ratings"
        ? { clubs: [{ ...CLUB_FACTS, key_players }] }
        : undefined,
    );
    renderPage();

    fireEvent.click(screen.getByRole("button", { name: "Alpha FC" }));

    const row = (await screen.findByText("Ada Key")).closest("li");
    expect(row).toHaveTextContent("common.age 33");
  });

  /**
   * Given a club chosen
   * When the chosen-club card is read
   * Then it ends with a Manage button named like the header's, and before a club is chosen the card
   *      has none (it only says to choose one).
   */
  it("puts a second Manage button at the foot of the chosen club's card", () => {
    renderPage();
    const card = screen.getByRole("complementary", { name: "teamSelect.card.label" });
    expect(within(card).queryByRole("button", { name: "teamSelect.manage" })).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Alpha FC" }));

    expect(screen.getAllByRole("button", { name: "teamSelect.manage" })).toHaveLength(2);
    expect(within(card).getByRole("button", { name: "teamSelect.manage" })).toBeEnabled();
    expect(card.lastElementChild).toContainElement(
      within(card).getByRole("button", { name: "teamSelect.manage" }),
    );
  });

  /**
   * Given a club chosen and the backend ready to start the career
   * When the header's Manage is pressed, and in a fresh screen the card's
   * Then each asks the backend for the same career: the same club with the same regions and
   *      competitions, one request each (one handler, not two copies).
   */
  it("starts the same career from the header's Manage and the card's", async () => {
    const requestsFrom = async (pressManage: () => void) => {
      vi.mocked(invoke).mockReset();
      vi.mocked(invoke).mockImplementation(async (command) =>
        command === "select_team"
          ? ({ manager: { display_name: "Sam Boss" } } as never)
          : undefined,
      );
      renderPage();
      fireEvent.click(screen.getByRole("button", { name: "Alpha FC" }));
      pressManage();
      await waitFor(() =>
        expect(vi.mocked(invoke).mock.calls.filter(([c]) => c === "select_team")).toHaveLength(1),
      );
      const request = careerRequest();
      cleanup();
      // Each request has a channel of its own for its progress: the career is the rest.
      return { ...request, onProgress: undefined };
    };

    const fromHeader = await requestsFrom(() =>
      fireEvent.click(within(pageHeader()).getByRole("button", { name: "teamSelect.manage" })),
    );
    const fromCard = await requestsFrom(() =>
      fireEvent.click(
        within(screen.getByRole("complementary", { name: "teamSelect.card.label" })).getByRole(
          "button",
          { name: "teamSelect.manage" },
        ),
      ),
    );

    expect(fromHeader).toMatchObject({ teamId: "team-1" });
    expect(fromCard).toEqual(fromHeader);
  });

  /**
   * Given the career being started from the card's Manage (the request has not answered)
   * When both buttons are read, and the header's is pressed too
   * Then both read as confirming and are disabled, and no second request is made.
   */
  it("shows both Manage buttons as confirming while the career starts", async () => {
    vi.mocked(invoke).mockImplementation(async (command) =>
      command === "select_team" ? await new Promise<never>(() => {}) : undefined,
    );
    renderPage();
    fireEvent.click(screen.getByRole("button", { name: "Alpha FC" }));

    fireEvent.click(
      within(screen.getByRole("complementary", { name: "teamSelect.card.label" })).getByRole(
        "button",
        { name: "teamSelect.manage" },
      ),
    );

    await waitFor(() =>
      expect(screen.getAllByRole("button", { name: "teamSelect.confirming" })).toHaveLength(2),
    );
    for (const button of screen.getAllByRole("button", { name: "teamSelect.confirming" })) {
      expect(button).toBeDisabled();
      fireEvent.click(button);
    }
    expect(vi.mocked(invoke).mock.calls.filter(([c]) => c === "select_team")).toHaveLength(1);
  });

  /**
   * Given a career that opened too late for 48 days of matches
   * When the backend says 12 of them are played
   * Then a progress bar named for those matches stands at a quarter, the days are in words beside
   *      it, and Back waits: leaving would not stop the career.
   */
  it("shows how many of the missed days are played while the career starts", async () => {
    const backend = await startCareer();

    backend.playDays({ days_played: 12, days: 48 });

    expect(
      screen.getByRole("progressbar", { name: "teamSelect.missedMatches.label" }),
    ).toHaveAttribute("aria-valuenow", "25");
    expect(screen.getByText("common.dayOfTotal 12/48")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "teamSelect.back" })).toBeDisabled();
  });

  /**
   * Given a club chosen and its facts loaded, so its simulation settings can be opened
   * When its career is starting, and then fails
   * Then the leagues, the clubs and the simulation settings cannot be used while it starts, since
   *      the request is already sent, and can be again afterwards.
   */
  it("holds the choice of club and simulation while the career starts", async () => {
    const backend = await startCareer();
    await screen.findByText(/^Ground · /);
    const simulation = screen.getByRole("button", { name: "teamSelect.simulation" });
    const choices = [
      screen.getByRole("navigation", { name: "teamSelect.rail.label" }),
      screen.getByRole("table", { name: "teamSelect.table.label" }),
    ];

    for (const choice of choices) expect(choice.closest("[inert]")).not.toBeNull();
    expect(simulation).toBeDisabled();

    await backend.refuse("be.error.liveMatch.inProgress");

    await waitFor(() => expect(simulation).toBeEnabled());
    for (const choice of choices) expect(choice.closest("[inert]")).toBeNull();
  });

  /**
   * Given a career that missed no match, so the backend reports no day
   * When it is starting
   * Then there is no progress bar.
   */
  it("shows no progress bar when the career missed no match", async () => {
    await startCareer();

    expect(screen.queryByRole("progressbar")).toBeNull();
  });

  /**
   * Given a career starting, with the last of its missed days played
   * When the backend answers with the game it made
   * Then that game is installed, made active and opened on the dashboard, once each, and none of it
   *      before the answer.
   */
  it("opens the career on the dashboard once its missed matches are played", async () => {
    const setGameState = vi.fn();
    const setGameActive = vi.fn();
    vi.mocked(useGameStore).mockReturnValue({
      gameState: buildGameState(),
      setGameState,
      setGameActive,
    } as unknown as ReturnType<typeof useGameStore>);
    const begun = { ...buildGameState(), career_token: 7 };
    const backend = await startCareer();

    backend.playDays({ days_played: 48, days: 48 });
    expect([setGameState, setGameActive, navigate].flatMap((spy) => spy.mock.calls)).toEqual([]);

    await backend.open(begun);

    await waitFor(() => expect(navigate).toHaveBeenCalled());
    expect(navigate.mock.calls).toEqual([["/dashboard"]]);
    expect(setGameState.mock.calls).toEqual([[begun]]);
    expect(setGameActive.mock.calls).toEqual([[true]]);
  });

  /**
   * Given a career starting, with some of its missed days played
   * When the backend fails it
   * Then the player is told why in words, with the save the error names, the bar is gone, and
   *      Manage and Back can be pressed again.
   */
  it("leaves the screen usable when the career fails to start", async () => {
    await i18nReady;
    const backend = await startCareer();
    backend.playDays({ days_played: 12, days: 48 });

    await backend.refuse("be.error.saveNotFound?saveId=career-42");

    await waitFor(() =>
      expect(within(pageHeader()).getByRole("button", { name: "teamSelect.manage" })).toBeEnabled(),
    );
    expect(showError).toHaveBeenCalledWith(
      "errors.title",
      "teamSelect.failedToSelectTeam Save 'career-42' not found.",
    );
    expect(screen.queryByRole("progressbar")).toBeNull();
    expect(screen.getByRole("button", { name: "teamSelect.back" })).toBeEnabled();
  });

  /**
   * Given a club chosen
   * When the keyboard's tab stops are listed in the order the page offers them
   * Then the card's Manage is the first stop after the clubs table's last (nothing sits between the
   *      table and it while the board has given no reasons), and the header's Manage, which is the other way to the same career, is
   *      before the table.
   */
  it("reaches the card's Manage right after the clubs table in tab order", () => {
    renderPage();
    fireEvent.click(screen.getByRole("button", { name: "Alpha FC" }));
    const stops = [
      ...document.querySelectorAll<HTMLElement>(
        'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex="-1"])',
      ),
    ];
    const table = screen.getByRole("table", { name: "teamSelect.table.label" });
    const tableStops = stops.filter((stop) => table.contains(stop));
    const lastInTable = tableStops[tableStops.length - 1] as HTMLElement;
    const cardManage = within(
      screen.getByRole("complementary", { name: "teamSelect.card.label" }),
    ).getByRole("button", { name: "teamSelect.manage" });
    const headerManage = within(pageHeader()).getByRole("button", {
      name: "teamSelect.manage",
    });

    expect(stops[stops.indexOf(lastInTable) + 1]).toBe(cardManage);
    expect(stops.indexOf(headerManage)).toBeLessThan(
      stops.indexOf(table.querySelector("button") as HTMLElement),
    );
  });

  /** The backend's answers of what each club's board would ask, and nothing for the rest. */
  function answerBoardPreviews(answers: Record<string, () => Promise<unknown>>) {
    vi.mocked(invoke).mockImplementation(async (command, args) =>
      command === "get_career_start_board_preview"
        ? answers[(args as { teamId: string }).teamId]()
        : null,
    );
  }

  const boardAsks = () => screen.queryByRole("region", { name: "home.board.previewTitle" });

  /**
   * Given two clubs in the table
   * When one is chosen
   * Then its card shows what its board would ask of a career begun there, asked of the backend for
   *      that club and no other
   */
  it("shows what the chosen club's board would ask, asked for that club alone", async () => {
    answerBoardPreviews({ "team-1": async () => boardPreview() });
    renderPage();
    expect(boardAsks()).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Alpha FC" }));

    const card = screen.getByRole("complementary", { name: "teamSelect.card.label" });
    const asked = await within(card).findByRole("region", { name: "home.board.previewTitle" });
    expect(
      within(asked).getByRole("heading", { level: 4, name: "home.board.cards.league" }),
    ).toBeInTheDocument();
    expect(within(asked).getByText("home.board.targetPlace")).toBeInTheDocument();
    expect(
      vi.mocked(invoke).mock.calls.filter(([c]) => c === "get_career_start_board_preview"),
    ).toEqual([["get_career_start_board_preview", { teamId: "team-1" }]]);
  });

  /**
   * Given a club whose board has answered, and another whose board has not yet
   * When the player moves from the first to the second
   * Then the first club's target is gone, not shown as the second's
   */
  it("never shows one club's target on another's card", async () => {
    answerBoardPreviews({
      "team-1": async () => boardPreview(),
      "team-2": () => new Promise(() => {}),
    });
    renderPage();
    fireEvent.click(screen.getByRole("button", { name: "Alpha FC" }));
    await waitFor(() => expect(boardAsks()).not.toBeNull());

    fireEvent.click(screen.getByRole("button", { name: "Bravo Town" }));

    expect(boardAsks()).toBeNull();
  });

  /**
   * Given a club whose board would set no target
   * When it is chosen
   * Then its card has no part for the board, and Manage is enabled
   */
  it("leaves the board out when it would set no target", async () => {
    answerBoardPreviews({ "team-1": async () => null });
    renderPage();

    fireEvent.click(screen.getByRole("button", { name: "Alpha FC" }));
    await act(async () => {});

    expect(invoke).toHaveBeenCalledWith("get_career_start_board_preview", { teamId: "team-1" });
    expect(boardAsks()).toBeNull();
    expect(within(pageHeader()).getByRole("button", { name: "teamSelect.manage" })).toBeEnabled();
  });

  /**
   * Given a club chosen, and the backend has not yet named its facts (its own competitions and
   *       regions)
   * When the header is read, and then the facts arrive
   * Then Simulation waits, so the dialog never shows the club as having no competitions of its own;
   *      with the facts it is available.
   */
  it("makes the simulation dialog wait for the chosen club's facts", async () => {
    vi.mocked(invoke).mockResolvedValue(undefined);
    renderPage();
    fireEvent.click(screen.getByRole("button", { name: "Alpha FC" }));
    expect(screen.getByRole("button", { name: "teamSelect.simulation" })).toBeDisabled();

    vi.mocked(invoke).mockImplementation(async (command) =>
      command === "get_team_selection_ratings" ? { clubs: [CLUB_FACTS] } : null,
    );
    cleanup();
    renderPage();
    fireEvent.click(screen.getByRole("button", { name: "Alpha FC" }));

    await waitFor(() =>
      expect(screen.getByRole("button", { name: "teamSelect.simulation" })).toBeEnabled(),
    );
  });

  /**
   * Given the simulation settings closed
   * When the header's Simulation button is pressed
   * Then the simulation dialog opens, naming the home region and the regions and competitions to
   *      simulate; Cancel closes it, and the settings are as they were.
   */
  it("opens the simulation dialog from the header, and Cancel closes it", () => {
    renderPage();

    fireEvent.click(screen.getByRole("button", { name: "teamSelect.simulation" }));

    const dialog = screen.getByRole("dialog", { name: "teamSelect.scope.title" });
    expect(within(dialog).getByRole("switch", { name: "Europe" })).toBeChecked();

    fireEvent.click(within(dialog).getByRole("button", { name: "common.cancel" }));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  /**
   * Given the simulation dialog open, with a setting changed (the only competition unchecked)
   * When it is dismissed, by Cancel, by the close button, or by Escape, and then reopened
   * Then the setting is as it was (the competition is checked again), and each time focus returned
   *      to the Simulation button that opened it: a dismissal discards the draft, however it is made.
   */
  it.each([
    ["Cancel", () => fireEvent.click(screen.getByRole("button", { name: "common.cancel" }))],
    [
      "the close button",
      () => fireEvent.click(screen.getByRole("button", { name: "common.close" })),
    ],
    ["Escape", () => fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" })],
  ])("discards the draft and returns focus when dismissed by %s", (_name, dismiss) => {
    renderPage();
    const opener = screen.getByRole("button", { name: "teamSelect.simulation" });
    opener.focus();
    fireEvent.click(opener);
    const competition = () =>
      screen.getByRole("checkbox", { name: "teamSelect.scope.simulate Premier League" });
    expect(competition()).toBeChecked();
    fireEvent.click(competition());
    expect(competition()).not.toBeChecked();

    dismiss();

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(opener).toHaveFocus();
    fireEvent.click(opener);
    expect(competition()).toBeChecked();
  });

  /**
   * Given the dialog open
   * When Apply is pressed
   * Then the dialog closes and the screen goes on with the settings applied.
   */
  it("closes the dialog when Apply is pressed", () => {
    renderPage();
    fireEvent.click(screen.getByRole("button", { name: "teamSelect.simulation" }));

    fireEvent.click(screen.getByRole("button", { name: "teamSelect.scope.apply" }));

    expect(screen.queryByRole("dialog")).toBeNull();
  });
});
