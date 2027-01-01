import { describe, it, expect, beforeEach } from "vitest";
import { useGameStore } from "./gameStore";
import type { GameStateData } from "./types";
import { createSeasonContext } from "../test-utils/factories";

// ---------------------------------------------------------------------------
// Reset store between tests
// ---------------------------------------------------------------------------

beforeEach(() => {
  useGameStore.setState({
    hasActiveGame: false,
    gameState: null,
    isDirty: false,
    showFiredModal: false,
  });
});

// Minimal GameStateData stub — only the fields the store cares about
const makeGameState = (overrides: Partial<GameStateData> = {}): GameStateData => ({
  season_context: createSeasonContext(),
  clock: { current_date: "2026-08-01", start_date: "2026-08-01" },
  manager: {
    display_name: "Test Manager",
    id: "mgr1",
    first_name: "Test",
    last_name: "Manager",
    date_of_birth: "1985-01-01",
    nationality: "GB",
    team_id: "team1",
    satisfaction: 50,
    fan_approval: 50,
    reputation: 500,
    career_stats: {
      matches_managed: 0,
      wins: 0,
      draws: 0,
      losses: 0,
      trophies: 0,
      best_finish: null,
    },
    career_history: [],
  },
  teams: [],
  players: [],
  staff: [],
  messages: [],
  league: null,
  news: [],
  board_objectives: [],
  scouting_assignments: [],
  ...overrides,
});

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

describe("useGameStore", () => {
  it("starts with default values", () => {
    const state = useGameStore.getState();
    expect(state.hasActiveGame).toBe(false);
    expect(state.gameState).toBeNull();
    expect(state.isDirty).toBe(false);
  });

  describe("setGameActive", () => {
    /** Given an inactive game, when a career opens, then the store marks it active. */
    it("marks the game active", () => {
      useGameStore.getState().setGameActive(true);
      expect(useGameStore.getState().hasActiveGame).toBe(true);
    });

    /** Given an active game, when it is deactivated, then the active flag clears. */
    it("can deactivate the game", () => {
      useGameStore.getState().setGameActive(true);
      useGameStore.getState().setGameActive(false);
      expect(useGameStore.getState().hasActiveGame).toBe(false);
    });
  });

  describe("setGameState", () => {
    it("stores game state data", () => {
      const gs = makeGameState();
      useGameStore.getState().setGameState(gs);
      expect(useGameStore.getState().gameState).toBe(gs);
    });

    it("prefers football_nation over raw nationality when hydrating entities", () => {
      const gs = makeGameState({
        manager: {
          ...makeGameState().manager,
          nationality: "GB",
          football_nation: "ENG",
        },
        players: [
          {
            id: "p1",
            match_name: "A. Allen",
            full_name: "Adam Allen",
            date_of_birth: "2008-01-01",
            nationality: "GB",
            football_nation: "ENG",
            position: "Goalkeeper",
            natural_position: "Goalkeeper",
            alternate_positions: [],
            training_focus: null,
            attributes: {
              pace: 50,
              stamina: 50,
              strength: 50,
              agility: 50,
              passing: 50,
              shooting: 50,
              tackling: 50,
              dribbling: 50,
              defending: 50,
              positioning: 50,
              vision: 50,
              decisions: 50,
              composure: 50,
              aggression: 50,
              teamwork: 50,
              leadership: 50,
              handling: 50,
              reflexes: 50,
              aerial: 50,
            },
            condition: 100,
            morale: 100,
            injury: null,
            team_id: "team1",
            retired: false,
            contract_end: null,
            wage: 0,
            market_value: 0,
            stats: {
              appearances: 0,
              goals: 0,
              assists: 0,
              clean_sheets: 0,
              yellow_cards: 0,
              red_cards: 0,
              avg_rating: 0,
              minutes_played: 0,
            },
            career: [],
            transfer_listed: false,
            loan_listed: false,
            transfer_offers: [],
            traits: [],
          },
        ],
        staff: [
          {
            id: "s1",
            first_name: "Sam",
            last_name: "Coach",
            display_name: "Sam Coach",
            date_of_birth: "1980-01-01",
            nationality: "British",
            football_nation: "ENG",
            role: "Coach",
            attributes: {
              coaching: 70,
              judgingAbility: 70,
              judgingPotential: 70,
              physiotherapy: 30,
            },
            team_id: "team1",
            specialization: null,
            wage: 0,
            contract_end: null,
          },
        ],
      });

      useGameStore.getState().setGameState(gs);

      const hydrated = useGameStore.getState().gameState;
      expect(hydrated).not.toBe(gs);
      expect(hydrated?.manager.nationality).toBe("ENG");
      expect(hydrated?.players[0].nationality).toBe("ENG");
      expect(hydrated?.staff[0].nationality).toBe("ENG");
    });

    it("hydrates manager directories consistently and preserves transfer logs", () => {
      type ExtendedGameState = GameStateData & {
        managers: Array<{
          id: string;
          first_name: string;
          last_name: string;
          date_of_birth: string;
          nationality: string;
          football_nation?: string;
          reputation: number;
          satisfaction: number;
          fan_approval: number;
          team_id: string | null;
          career_stats: GameStateData["manager"]["career_stats"];
          career_history: GameStateData["manager"]["career_history"];
        }>;
        league: NonNullable<GameStateData["league"]> & {
          transfer_log: Array<{
            date: string;
            from_team_id: string;
            to_team_id: string;
            player_id: string;
            fee: number;
          }>;
        };
      };

      const gs = {
        ...makeGameState(),
        managers: [
          {
            ...makeGameState().manager,
            id: "mgr-ai-1",
            nationality: "GB",
            football_nation: "ENG",
            team_id: "team2",
          },
        ],
        league: {
          id: "league-1",
          name: "Premier Division",
          season: 2026,
          fixtures: [],
          standings: [],
          transfer_log: [
            {
              date: "2026-08-02",
              from_team_id: "team2",
              to_team_id: "team3",
              player_id: "p9",
              fee: 1200000,
            },
          ],
        },
      } as ExtendedGameState;

      useGameStore.getState().setGameState(gs);

      const hydrated = useGameStore.getState().gameState as ExtendedGameState | null;
      expect(hydrated?.managers[0].nationality).toBe("ENG");
      expect(hydrated?.league.transfer_log).toEqual(gs.league.transfer_log);
    });

    it("marks state as dirty", () => {
      useGameStore.getState().setGameState(makeGameState());
      expect(useGameStore.getState().isDirty).toBe(true);
    });

    it("replaces previous game state", () => {
      const gs1 = makeGameState({
        clock: { current_date: "2026-08-01", start_date: "2026-08-01" },
      });
      const gs2 = makeGameState({
        clock: { current_date: "2026-09-01", start_date: "2026-08-01" },
      });
      useGameStore.getState().setGameState(gs1);
      useGameStore.getState().setGameState(gs2);
      expect(useGameStore.getState().gameState?.clock.current_date).toBe("2026-09-01");
    });
  });

  /** Given a cup before the league, when the game arrives, then the store keeps both without picking one. */
  it("keeps the supplied competitions without building a second table for the session", () => {
    const common = { participant_ids: ["team1"], fixtures: [], standings: [], season: 1 };
    const game = makeGameState({
      competitions: [
        { ...common, id: "cup", name: "Cup", kind: "Cup" },
        { ...common, id: "division", name: "Division", kind: "League" },
      ],
    });

    useGameStore.getState().setGameState(game);

    const { gameState, sessionState } = useGameStore.getState();
    expect(gameState?.competitions).toEqual(game.competitions);
    expect(sessionState?.manager.team_id).toBe("team1");
    expect(sessionState).not.toHaveProperty("user_competition");
  });

  describe("unread news badge", () => {
    const article = (id: string, date: string, read: boolean) => ({
      id,
      headline: "H",
      body: "B",
      source: "S",
      date,
      category: "Editorial",
      read,
      team_ids: [],
      player_ids: [],
      match_score: null,
    });

    it("excludes future-dated articles from the unread count", () => {
      const gs = makeGameState({
        clock: { current_date: "2026-02-15T00:00:00+00:00", start_date: "2026-08-01" },
        news: [
          article("past", "2026-02-10", false),
          article("today", "2026-02-15T08:00:00+00:00", false),
          article("future", "2026-06-03", false),
          article("read", "2026-02-01", true),
        ],
      });
      useGameStore.getState().setGameState(gs);

      // Past + same-day unread count; the future-dated article (e.g. a World
      // Cup kickoff) must not inflate the badge before it happens.
      expect(useGameStore.getState().sessionState?.unread_news_count).toBe(2);
    });
  });

  describe("setMessages", () => {
    const makeMessages = (reads: boolean[]) =>
      reads.map((read, index) => ({
        id: `m${index}`,
        read,
      })) as unknown as GameStateData["messages"];

    it("patches gameState.messages and re-derives the unread count", () => {
      useGameStore
        .getState()
        .setGameState(makeGameState({ messages: makeMessages([false, false]) }));
      expect(useGameStore.getState().sessionState?.unread_messages_count).toBe(2);

      useGameStore.getState().setMessages(makeMessages([true, false]));

      expect(useGameStore.getState().gameState?.messages).toHaveLength(2);
      expect(useGameStore.getState().sessionState?.unread_messages_count).toBe(1);
    });

    it("is a no-op when there is no active game", () => {
      useGameStore.getState().setMessages(makeMessages([false]));
      expect(useGameStore.getState().gameState).toBeNull();
    });
  });

  describe("clearGame", () => {
    it("resets all fields to initial state", () => {
      useGameStore.getState().setGameActive(true);
      useGameStore.getState().setGameState(makeGameState());
      useGameStore.getState().clearGame();

      const state = useGameStore.getState();
      expect(state.hasActiveGame).toBe(false);
      expect(state.gameState).toBeNull();
      expect(state.isDirty).toBe(false);
    });
  });

  describe("isDirty / markClean", () => {
    it("is false initially", () => {
      expect(useGameStore.getState().isDirty).toBe(false);
    });

    it("becomes true after setGameState", () => {
      useGameStore.getState().setGameState(makeGameState());
      expect(useGameStore.getState().isDirty).toBe(true);
    });

    it("resets to false after markClean", () => {
      useGameStore.getState().setGameState(makeGameState());
      useGameStore.getState().markClean();
      expect(useGameStore.getState().isDirty).toBe(false);
    });

    it("resets to false after clearGame", () => {
      useGameStore.getState().setGameState(makeGameState());
      useGameStore.getState().clearGame();
      expect(useGameStore.getState().isDirty).toBe(false);
    });
  });

  describe("the sacking letter", () => {
    const career = (career_token: number, revision: number) =>
      makeGameState({ career_token, revision });

    /**
     * Given a letter waiting for the sacked manager to be back at the dashboard
     * When a later snapshot of his career arrives
     * Then it still waits
     */
    it("waits through later snapshots of the same career", () => {
      useGameStore.getState().setGameState(career(3, 1));
      useGameStore.getState().announceSacking(career(3, 1));

      useGameStore.getState().setGameState(career(3, 2));

      expect(useGameStore.getState().showFiredModal).toBe(true);
    });

    /**
     * Given a letter waiting for the sacked manager to be back at the dashboard
     * When another career is installed over his
     * Then it is gone: that career's manager was not sacked
     */
    it("does not follow into another career", () => {
      useGameStore.getState().setGameState(career(3, 1));
      useGameStore.getState().announceSacking(career(3, 1));

      useGameStore.getState().setGameState(career(4, 0));

      expect(useGameStore.getState().showFiredModal).toBe(false);
    });

    /**
     * Given another career on screen, installed while the old one's answer was on its way
     * When the old career's manager is announced as sacked
     * Then no letter opens for the manager on screen
     */
    it("does not open for the manager of another career", () => {
      useGameStore.getState().setGameState(career(4, 0));

      useGameStore.getState().announceSacking(career(3, 2));

      expect(useGameStore.getState().showFiredModal).toBe(false);
    });
  });

  // The career epoch is what slow calls compare to know their career is still the open one. A career
  // installed from outside the screens (the MCP `game_load_save` tool, then a `game-state-changed`
  // refetch) never goes through setGameActive, so the snapshot's own career token has to count (#1438).
  describe("career epoch", () => {
    const career = (career_token: number, revision = 0) =>
      makeGameState({ career_token, revision, news: [] });
    const epoch = () => useGameStore.getState().careerEpoch;

    /**
     * Given a game shown, and a snapshot of a different career (a later career token) arriving
     * When the store takes it
     * Then the career epoch moves: what was asked in the old career must not show its answer in the
     *      new one.
     */
    it("counts a career installed over the held one as a new career", () => {
      useGameStore.setState({ gameState: null });
      useGameStore.getState().setGameState(career(3));
      const before = epoch();

      useGameStore.getState().setGameState(career(4));

      expect(epoch()).toBe(before + 1);
    });

    /**
     * Given a game shown, and a later snapshot of the same career (a higher revision, or a repeat)
     * When the store takes it
     * Then the epoch stays: it is the same career still.
     */
    it("keeps the epoch for later snapshots of the same career", () => {
      useGameStore.setState({ gameState: null });
      useGameStore.getState().setGameState(career(3, 1));
      const before = epoch();

      useGameStore.getState().setGameState(career(3, 2));
      useGameStore.getState().setGameState(career(3, 2));

      expect(epoch()).toBe(before);
    });

    /**
     * Given nothing shown yet (a window that just opened, or a game that was left)
     * When the first snapshot arrives
     * Then the epoch does not move for it: opening a game counts through setGameActive, once.
     */
    it("does not count the first game shown", () => {
      useGameStore.setState({ gameState: null });
      const before = epoch();

      useGameStore.getState().setGameState(career(3));

      expect(epoch()).toBe(before);
    });

    /**
     * Given a game shown and an older career's snapshot (a lower token) arriving late
     * When the store drops it
     * Then the epoch does not move for a snapshot that was never shown.
     */
    it("does not count an older career's snapshot that is dropped", () => {
      useGameStore.setState({ gameState: null });
      useGameStore.getState().setGameState(career(4));
      const before = epoch();

      useGameStore.getState().setGameState(career(3));

      expect(epoch()).toBe(before);
      expect(useGameStore.getState().gameState?.career_token).toBe(4);
    });
  });

  // A refetch that was slow (a `game-state-changed` the Dashboard asked for) can resolve after a
  // newer game was already shown: the newest snapshot wins, whichever order they arrive in (#1394).
  describe("snapshot order", () => {
    const heldAt = (revision: number, career_token = 3) =>
      makeGameState({ career_token, revision, news: [] });

    /**
     * Given the game at revision 6 is shown
     * When the older snapshot (revision 5) of the same career resolves after it
     * Then the screen keeps revision 6, and the dropped snapshot does not mark the game dirty.
     */
    it("keeps the newer game when an older snapshot arrives after it", () => {
      const { setGameState, markClean } = useGameStore.getState();
      setGameState(heldAt(6));
      markClean();

      setGameState(heldAt(5));

      expect(useGameStore.getState().gameState?.revision).toBe(6);
      expect(useGameStore.getState().isDirty).toBe(false);
    });

    /**
     * Given two refetches started in order A (revision 5) then B (revision 6)
     * When B resolves first and A last
     * Then the game shown is B's.
     */
    it("shows the second of two refetches that resolve in reverse order", () => {
      const { setGameState } = useGameStore.getState();

      setGameState(heldAt(6));
      setGameState(heldAt(5));

      expect(useGameStore.getState().gameState?.revision).toBe(6);
    });

    /**
     * Given revision 5 is shown
     * When a newer snapshot, and then the same revision again, arrive
     * Then both are applied (the same revision is the same content).
     */
    it("applies a newer snapshot and an equal one", () => {
      const { setGameState } = useGameStore.getState();
      // Same numbers, told apart by who the manager is: the revision alone could not say whether
      // the second snapshot replaced the first or was dropped.
      const named = (display_name: string, revision: number) => {
        const base = heldAt(revision);
        return { ...base, manager: { ...base.manager, display_name } };
      };
      setGameState(named("First", 5));

      setGameState(named("Second", 7));
      expect(useGameStore.getState().gameState?.revision).toBe(7);
      expect(useGameStore.getState().gameState?.manager.display_name).toBe("Second");
      setGameState(named("Third", 7));
      expect(useGameStore.getState().gameState?.manager.display_name).toBe("Third");
    });

    /**
     * Given career 3 is shown at a high revision
     * When a game of a later career (token 4, revision 0) is installed, then a late snapshot of
     *      career 3 resolves
     * Then the later career is shown and stays.
     */
    it("shows a later career at revision 0 and refuses a late snapshot of the earlier one", () => {
      const { setGameState } = useGameStore.getState();
      setGameState(heldAt(40, 3));

      setGameState(heldAt(0, 4));
      setGameState(heldAt(41, 3));

      expect(useGameStore.getState().gameState?.career_token).toBe(4);
      expect(useGameStore.getState().gameState?.revision).toBe(0);
    });

    /**
     * Given the game was cleared (the player left it)
     * When any snapshot arrives
     * Then it is applied: nothing is held to be older than.
     */
    it("applies a snapshot after the game was cleared", () => {
      const { setGameState, clearGame } = useGameStore.getState();
      setGameState(heldAt(40, 3));
      clearGame();

      setGameState(heldAt(1, 3));

      expect(useGameStore.getState().gameState?.revision).toBe(1);
    });
  });
});
