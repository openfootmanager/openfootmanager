import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import i18n, { i18nReady } from "../i18n";
import type { GameStateData } from "../store/gameStore";
import type { BoardExpectationView } from "../store/generated/BoardExpectationView";
import type { ManagerStanding } from "../store/generated/ManagerStanding";
import { createSeasonContext } from "../test-utils/factories";
import Dashboard from "./Dashboard";
import { createBackendFinanceSnapshot, createGameState } from "./Dashboard.testFixtures";

const invokeMock = vi.fn();
let gameState = createGameState();

vi.mock("react-router-dom", () => ({ useNavigate: () => vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({ onCloseRequested: () => Promise.resolve(() => {}) }),
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => {}) }));

vi.mock("../store/gameStore", () => {
  const state = () => ({
    hasActiveGame: true,
    gameState,
    setGameState: vi.fn(),
    clearGame: vi.fn(),
    isDirty: false,
    markClean: vi.fn(),
  });
  const useGameStore = (select?: (held: ReturnType<typeof state>) => unknown) =>
    select ? select(state()) : state();
  return { useGameStore: Object.assign(useGameStore, { getState: state }) };
});

vi.mock("../store/settingsStore", () => {
  const getState = () => ({
    settings: { language: "en", default_match_mode: "live", sidebar_collapsed: false },
    currency: { code: "EUR", symbol: "€", exchange_rate: 1 },
    supportedCurrencies: { EUR: { code: "EUR", symbol: "€", exchange_rate: 1 } },
    loaded: true,
  });
  const state = () => ({ ...getState(), loadSettings: vi.fn(), updateSettings: vi.fn() });
  const useSettingsStore = (select?: (held: ReturnType<typeof state>) => unknown) =>
    select ? select(state()) : state();
  return { useSettingsStore: Object.assign(useSettingsStore, { getState }) };
});

vi.mock("../hooks/useAdvanceTime", () => ({
  useAdvanceTime: () => ({
    isAdvancing: false,
    showContinueMenu: false,
    setShowContinueMenu: vi.fn(),
    showMatchConfirm: false,
    setShowMatchConfirm: vi.fn(),
    matchMode: "live",
    setMatchMode: vi.fn(),
    blockerModal: null,
    setBlockerModal: vi.fn(),
    handleContinue: vi.fn(),
    handleConfirmMatch: vi.fn(),
    handleSkipToMatchDay: vi.fn(),
  }),
}));

vi.mock("../components/dashboard/DashboardSidebar", () => ({
  default: ({ onNavClick }: { onNavClick: (tab: string) => void }) => (
    <>
      <button type="button" onClick={() => onNavClick("Manager")}>
        nav-manager
      </button>
      <button type="button" onClick={() => onNavClick("Home")}>
        nav-home
      </button>
    </>
  ),
}));
vi.mock("../components/dashboard/DashboardHeader", () => ({
  default: () => <button type="button">Continue</button>,
}));
vi.mock("../components/dashboard/DashboardOverlays", () => ({ default: () => null }));
vi.mock("../components/dashboard/FiredModal", () => ({ default: () => null }));

type ChangeTransition = (transition: unknown) => void;
/** What the end-of-season screen last had to report its rollover to, for a report that comes late. */
let reportRollover: ChangeTransition | null = null;

/** The end-of-season screen's part here: it stands in Home's place until its last button. */
vi.mock("../components/EndOfSeasonScreen", () => ({
  default: ({ onTransitionChange }: { onTransitionChange: ChangeTransition }) => {
    reportRollover = onTransitionChange;
    return (
      <>
        <button type="button" onClick={() => onTransitionChange({ summary: {}, step: "ceremony" })}>
          start-ceremony
        </button>
        <button type="button" onClick={() => onTransitionChange(null)}>
          finish-ceremony
        </button>
      </>
    );
  },
}));

// Home itself is real, with the board's card; the cards beside it are not what is asked here.
vi.mock("../components/NextMatchDisplay", () => ({ default: () => null }));
vi.mock("../components/home/HomeSquadOverviewCard", () => ({ default: () => null }));
vi.mock("../components/home/JobOpportunitiesCard", () => ({ default: () => null }));

type Requests<T> = { resolve: (answer: T) => void; reject: (error: Error) => void }[];

function standing(overrides: Partial<ManagerStanding> = {}): ManagerStanding {
  return {
    board: "under_threat",
    fans: "mixed",
    warning: "warned",
    warning_cause: "finances",
    demands: { met: 0, total: 1, wage_budget_kept: null },
    objectives: "none",
    ...overrides,
  };
}

const TARGET: BoardExpectationView = {
  competition_id: "l1",
  competition_name: "Premier Division",
  season: 2026,
  in_play: true,
  scope: "full_edition",
  position_target: 5,
  points_floor: 53,
  requested_points: 57.5,
  games: 38,
  expected_wins: 15,
  progress: { place: 8, clubs: 20, points: 26, won: 7, played: 20, remaining: 18 },
  pace: { judged: 20, earned: 26, expected: 30.4, line: 28, on_course_from: 28, on_course: false },
  basis: null,
  pressure: { results: -9, finance: -17, review: 0, drift: 0, cause: "finances" },
};

/** The backend's answers, by command; null for any other. */
let answers: Record<string, () => unknown>;

/** Leaves every request for `command` out until the test answers it, in the order asked. */
function control<T>(command: string): Requests<T> {
  const requests: Requests<T> = [];
  answers[command] = () => new Promise<T>((resolve, reject) => requests.push({ resolve, reject }));
  return requests;
}

/** The day moves on: the store holds a new game, as after every change of it. */
function nextGame(overrides: Partial<GameStateData> = {}): GameStateData {
  return { ...createGameState(), ...overrides };
}

const alertLink = (text: RegExp) => screen.queryByRole("button", { name: text });
const boardCard = () => screen.getByRole("region", { name: "Board Objectives" });
/** The region that announces the board's warning, apart from the alert. */
const announcer = () =>
  screen.getAllByRole("status").find((status) => status.classList.contains("sr-only"));

describe("the dashboard's alerts", () => {
  beforeEach(async () => {
    await i18nReady;
    await i18n.changeLanguage("en");
    window.localStorage.clear();
    reportRollover = null;
    gameState = nextGame();
    answers = {
      check_blocking_actions: () => [],
      get_active_game: () => gameState,
      get_finance_snapshot: () => ({ snapshot: createBackendFinanceSnapshot() }),
      get_squad: () => [],
      get_unread_mail: () => ({ unread: 0, urgent: 0 }),
    };
    invokeMock.mockReset();
    invokeMock.mockImplementation(async (command: string) => answers[command]?.() ?? null);
    vi.spyOn(console, "error").mockImplementation(() => {});
  });

  describe("the board's warning", () => {
    /**
     * Given the board has warned the manager and finances concern it, at a club whose finances are
     *       critical too
     * When the dashboard is drawn
     * Then the board's alert comes before the finance alert
     */
    it("leads the alerts", async () => {
      answers.get_manager_standing = () => standing();
      answers.get_finance_snapshot = () => ({
        snapshot: {
          ...createBackendFinanceSnapshot(),
          runway_status: "critical",
          cash_runway_weeks: 2,
          overall_status: "critical",
        },
      });
      answers.get_board_expectation = () => TARGET;
      render(<Dashboard />);

      const board = await screen.findByRole("button", { name: /^The board has warned you/ });
      const finances = await screen.findByRole("button", { name: /^Finances critical/ });
      expect(
        board.compareDocumentPosition(finances) & Node.DOCUMENT_POSITION_FOLLOWING,
      ).toBeTruthy();
    });

    /**
     * Given no warning on record
     * When the dashboard is drawn
     * Then there is no board alert and nothing is announced
     */
    it("is absent when the board holds none", async () => {
      answers.get_manager_standing = () => standing({ warning: "none" });
      answers.get_board_expectation = () => TARGET;
      render(<Dashboard />);

      expect(await screen.findByText("Board satisfaction: 50%")).toBeInTheDocument();
      expect(screen.queryByText(/The board has warned you/)).not.toBeInTheDocument();
      expect(announcer()).toBeEmptyDOMElement();
    });

    /**
     * Given a target the board has set, and a warning
     * When the player opens the alert from another tab
     * Then Home opens with the focus on the board's card
     */
    it("opens the board's card", async () => {
      answers.get_manager_standing = () => standing();
      answers.get_board_expectation = () => TARGET;
      render(<Dashboard />);
      fireEvent.click(screen.getByRole("button", { name: "nav-manager" }));
      await waitFor(() => expect(screen.queryByRole("region")).not.toBeInTheDocument());

      fireEvent.click(await screen.findByRole("button", { name: /^The board has warned you/ }));

      await waitFor(() => expect(boardCard()).toHaveFocus());
    });

    /**
     * Given a warned manager whose board has set no target and no objectives, so Home has no board
     *       card
     * When the dashboard is drawn
     * Then the warning is there to read, and is not a button that would lead nowhere
     */
    it("is a notice and not a link when Home has no board card", async () => {
      answers.get_manager_standing = () => standing();
      render(<Dashboard />);

      expect(await screen.findAllByText(/^The board has warned you/)).toHaveLength(2);
      expect(alertLink(/The board has warned you/)).not.toBeInTheDocument();
    });

    /**
     * Given a warned manager at the season's end, then in the ceremony of a rollover whose new game
     *       says the season is no longer complete
     * When the end-of-season screen stands in Home's place, and when it is done
     * Then the warning is a notice all the while, and leads to the board's card again after it
     */
    it("is a notice while the end-of-season screen stands in Home's place", async () => {
      answers.get_manager_standing = () => standing();
      answers.get_board_expectation = () => TARGET;
      gameState = nextGame({ season_context: createSeasonContext({ season_complete: true }) });
      const { rerender } = render(<Dashboard />);
      expect(await screen.findAllByText(/^The board has warned you/)).toHaveLength(2);
      expect(alertLink(/The board has warned you/)).not.toBeInTheDocument();

      fireEvent.click(screen.getByRole("button", { name: "start-ceremony" }));
      gameState = nextGame();
      await act(async () => rerender(<Dashboard />));
      expect(screen.getAllByText(/^The board has warned you/)).toHaveLength(2);
      expect(alertLink(/The board has warned you/)).not.toBeInTheDocument();

      fireEvent.click(screen.getByRole("button", { name: "finish-ceremony" }));
      expect(alertLink(/The board has warned you/)).toBeInTheDocument();
      expect(boardCard()).toBeInTheDocument();
    });

    /** A season just finished, in the career `careerToken`. */
    const finishedSeason = (careerToken: number) =>
      nextGame({
        career_token: careerToken,
        season_context: createSeasonContext({ season_complete: true }),
      });

    /**
     * Given a career in its rollover's ceremony
     * When another career is loaded in its place
     * Then the ceremony is gone: the new career has its board card, and its warning leads there
     */
    it("leads to the board's card in a career loaded during another's ceremony", async () => {
      answers.get_manager_standing = () => standing();
      answers.get_board_expectation = () => TARGET;
      gameState = finishedSeason(1);
      const { rerender } = render(<Dashboard />);
      fireEvent.click(await screen.findByRole("button", { name: "start-ceremony" }));

      gameState = nextGame({ career_token: 2 });
      await act(async () => rerender(<Dashboard />));

      expect(screen.queryByRole("button", { name: "finish-ceremony" })).not.toBeInTheDocument();
      expect(
        await screen.findByRole("button", { name: /^The board has warned you/ }),
      ).toBeInTheDocument();
      expect(boardCard()).toBeInTheDocument();
    });

    /**
     * Given a career whose rollover is still being worked out when another is loaded, and that one
     *       in a ceremony of its own
     * When the first career's rollover reports at last
     * Then the second career's ceremony stands
     */
    it("keeps a career's ceremony when an older career's rollover reports late", async () => {
      answers.get_board_expectation = () => TARGET;
      gameState = finishedSeason(1);
      const { rerender } = render(<Dashboard />);
      await screen.findByRole("button", { name: "start-ceremony" });
      const reportOldRollover = reportRollover;

      gameState = finishedSeason(2);
      await act(async () => rerender(<Dashboard />));
      fireEvent.click(screen.getByRole("button", { name: "start-ceremony" }));
      gameState = nextGame({ career_token: 2 });
      await act(async () => rerender(<Dashboard />));
      await act(async () => reportOldRollover?.({ summary: {}, step: "ceremony" }));

      expect(reportOldRollover).not.toBeNull();
      expect(screen.getByRole("button", { name: "finish-ceremony" })).toBeInTheDocument();
      expect(screen.queryByRole("region", { name: "Board Objectives" })).not.toBeInTheDocument();
    });

    /**
     * Given Home open under a warning over results
     * When the game changes and the board's concern has moved to both
     * Then the alert and the card move together, from one request a game: the two never disagree
     */
    it("says the same as the board's card, from one request", async () => {
      const requests = control<ManagerStanding>("get_manager_standing");
      answers.get_board_expectation = () => TARGET;
      const { rerender } = render(<Dashboard />);
      await act(async () => requests[0]?.resolve(standing({ warning_cause: "results" })));
      expect(alertLink(/What concerns it now: your results$/)).toBeInTheDocument();
      expect(boardCard()).toHaveTextContent("The board blames your results.");

      gameState = nextGame();
      rerender(<Dashboard />);
      expect(requests).toHaveLength(2);
      await act(async () => requests[1]?.resolve(standing({ warning_cause: "both" })));

      expect(alertLink(/your results and the club's finances$/)).toBeInTheDocument();
      expect(boardCard()).toHaveTextContent(
        "The board blames your results and the club's finances.",
      );
    });

    /**
     * Given Home open under a warning
     * When the game changes and the request for the standing fails
     * Then the alert and the card both stop claiming a warning that may have been lifted
     */
    it("goes from the alert and the card together when its refresh fails", async () => {
      const requests = control<ManagerStanding>("get_manager_standing");
      answers.get_board_expectation = () => TARGET;
      const { rerender } = render(<Dashboard />);
      await act(async () => requests[0]?.resolve(standing()));
      expect(boardCard()).toHaveTextContent("The board blames the club's finances.");

      gameState = nextGame();
      rerender(<Dashboard />);
      await act(async () => requests[1]?.reject(new Error("no answer")));

      expect(screen.queryByText(/The board has warned you/)).not.toBeInTheDocument();
      expect(boardCard()).not.toHaveTextContent("The board blames");
      expect(announcer()).toBeEmptyDOMElement();
    });

    /**
     * Given the Manager tab open
     * When the standing answers
     * Then the tab shows it from the dashboard's own request: opening the tab asks no second one
     */
    it("shares its one request with the Manager tab", async () => {
      answers.get_manager_standing = () => standing({ warning: "final_warning" });
      render(<Dashboard />);
      fireEvent.click(screen.getByRole("button", { name: "nav-manager" }));

      // The tab's own line, and the region that announces the warning.
      expect(await screen.findAllByText(i18n.t("manager.boardFinalWarning"))).toHaveLength(2);
      const asked = invokeMock.mock.calls.filter(([command]) => command === "get_manager_standing");
      expect(asked).toHaveLength(1);
    });

    /**
     * Given a player whose focus is on Continue, and a standing still to come
     * When the warning arrives, and when a later one is final
     * Then each is announced by a region that was there before it, apart from the alert's button,
     *      and the focus stays where it was
     */
    it("is announced when it arrives and when it worsens, without moving the focus", async () => {
      const requests = control<ManagerStanding>("get_manager_standing");
      answers.get_board_expectation = () => TARGET;
      const { rerender } = render(<Dashboard />);
      const region = announcer();
      expect(region).toBeEmptyDOMElement();
      const focused = screen.getByRole("button", { name: "Continue" });
      focused.focus();

      await act(async () => requests[0]?.resolve(standing()));
      expect(announcer()).toBe(region);
      expect(region).toHaveTextContent(/^The board has warned you\.$/);
      expect(region?.closest("button")).toBeNull();

      gameState = nextGame();
      rerender(<Dashboard />);
      await act(async () => requests[1]?.resolve(standing({ warning: "final_warning" })));
      expect(announcer()).toBe(region);
      expect(region).toHaveTextContent(/^You are on a final warning\.$/);
      expect(focused).toHaveFocus();
    });

    /**
     * Given a warning over results already announced
     * When the board's concern moves to the finances
     * Then the alert's words change and the region's do not: it is the same warning
     */
    it("is not announced again when only the board's concern moves", async () => {
      const requests = control<ManagerStanding>("get_manager_standing");
      const { rerender } = render(<Dashboard />);
      await act(async () => requests[0]?.resolve(standing({ warning_cause: "results" })));
      const announced = announcer()?.textContent;
      expect(announced).toBe("The board has warned you.");

      gameState = nextGame();
      rerender(<Dashboard />);
      await act(async () => requests[1]?.resolve(standing({ warning_cause: "finances" })));

      expect(screen.getByText(/What concerns it now: the club's finances$/)).toBeInTheDocument();
      expect(announcer()?.textContent).toBe(announced);
    });

    /**
     * Given a warning already announced, and a refresh that then fails
     * When the next one answers with the same warning, and a later one with a final warning
     * Then the alert is back with no second announcement, and the final warning is announced
     */
    it("is not announced again when an answer returns after a failure", async () => {
      const requests = control<ManagerStanding>("get_manager_standing");
      const { rerender } = render(<Dashboard />);
      const refresh = async (settle: (request: Requests<ManagerStanding>[number]) => void) => {
        gameState = nextGame();
        rerender(<Dashboard />);
        const latest = requests[requests.length - 1];
        await act(async () => latest && settle(latest));
      };
      await act(async () => requests[0]?.resolve(standing()));
      await refresh((request) => request.reject(new Error("no answer")));

      await refresh((request) => request.resolve(standing()));
      expect(screen.getByText(/^The board has warned you/)).toBeInTheDocument();
      expect(announcer()).toBeEmptyDOMElement();

      await refresh((request) => request.resolve(standing({ warning: "final_warning" })));
      expect(announcer()).toHaveTextContent("You are on a final warning.");
    });

    /**
     * Given a warning announced at one club, lifted there or left behind by a move
     * When the board warns the manager again
     * Then it is announced: it is a new warning
     */
    it.each([
      { after: "it was lifted", teamId: "team-1", between: "none" as const },
      { after: "a move to another club", teamId: "team-2", between: null },
    ])("is announced again after $after", async ({ teamId, between }) => {
      const requests = control<ManagerStanding>("get_manager_standing");
      const { rerender } = render(<Dashboard />);
      await act(async () => requests[0]?.resolve(standing()));
      if (between) {
        gameState = nextGame();
        rerender(<Dashboard />);
        await act(async () => requests[1]?.resolve(standing({ warning: between })));
      } else {
        gameState = nextGame();
        gameState.manager.team_id = teamId;
        rerender(<Dashboard />);
      }
      expect(announcer()).toBeEmptyDOMElement();

      gameState = nextGame();
      gameState.manager.team_id = teamId;
      rerender(<Dashboard />);
      const latest = requests[requests.length - 1];
      await act(async () => latest?.resolve(standing()));
      expect(announcer()).toHaveTextContent("The board has warned you.");
    });
  });

  describe("the club's finances", () => {
    type FinanceAnswer = { snapshot: ReturnType<typeof createBackendFinanceSnapshot> };

    const critical = (): FinanceAnswer => ({
      snapshot: {
        ...createBackendFinanceSnapshot(),
        runway_status: "critical",
        cash_runway_weeks: 2,
        overall_status: "critical",
      },
    });
    const crisis = () => screen.queryByText(/^Finances critical/);

    /**
     * Given a club whose cash looks short from its balance alone, and whose only trouble the
     *       backend sees is a wage bill at 105% of its budget
     * When the dashboard is drawn
     * Then the alert is the backend's: wage pressure, and no crisis
     */
    it("reads the backend's cash verdict instead of a false local crisis", async () => {
      const [team] = gameState.teams;
      const [player] = gameState.players;
      if (!team || !player) throw new Error("expected managed team and player");
      team.finance = 20000;
      team.wage_budget = 20000;
      player.wage = 10000;
      answers.get_finance_snapshot = () => ({
        snapshot: {
          ...createBackendFinanceSnapshot(),
          weekly_recurring_income: 15200,
          projected_weekly_net: 5200,
          wage_budget_status: "warning",
          wage_budget_usage_percent: 105,
          overall_status: "warning",
        },
      });
      render(<Dashboard />);

      expect(await screen.findByText("Wage bill at 105% of budget")).toBeInTheDocument();
      expect(invokeMock).toHaveBeenCalledWith("get_finance_snapshot", { teamId: "team-1" });
      expect(crisis()).not.toBeInTheDocument();
    });

    /**
     * Given a backend verdict of critical
     * When the dashboard is drawn
     * Then it says the finances are critical
     */
    it("shows a crisis when the backend's verdict is critical", async () => {
      answers.get_finance_snapshot = critical;
      render(<Dashboard />);

      expect(await screen.findByText(/^Finances critical/)).toBeInTheDocument();
    });

    /**
     * Given a crisis on screen
     * When the verdict is asked again at the same club, and then at another
     * Then it stays while the same club's is on its way, and goes with the club
     */
    it("keeps the last verdict for the same club and drops it for another", async () => {
      const requests = control<FinanceAnswer>("get_finance_snapshot");
      const { rerender } = render(<Dashboard />);
      await act(async () => requests[0]?.resolve(critical()));
      expect(crisis()).toBeInTheDocument();

      gameState = nextGame();
      rerender(<Dashboard />);
      expect(requests).toHaveLength(2);
      expect(crisis()).toBeInTheDocument();

      gameState = nextGame();
      gameState.manager.team_id = "team-2";
      rerender(<Dashboard />);
      expect(requests).toHaveLength(3);
      expect(crisis()).not.toBeInTheDocument();
    });

    /**
     * Given a verdict still out when the manager changes club, and again when he changes back
     * When the old requests are answered late
     * Then none of them shows: a verdict belongs to the game it was asked for
     */
    it("ignores a late verdict of a game that is gone", async () => {
      const firstGame = gameState;
      const requests = control<FinanceAnswer>("get_finance_snapshot");
      const { rerender } = render(<Dashboard />);

      gameState = nextGame();
      gameState.manager.team_id = "team-2";
      rerender(<Dashboard />);
      expect(requests).toHaveLength(2);
      await act(async () => requests[1]?.resolve(critical()));
      expect(crisis()).toBeInTheDocument();

      gameState = firstGame;
      rerender(<Dashboard />);
      expect(requests).toHaveLength(3);
      expect(crisis()).not.toBeInTheDocument();
      await act(async () => requests[0]?.resolve(critical()));
      expect(crisis()).not.toBeInTheDocument();
    });
  });
});
