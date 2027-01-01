import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { type ComponentProps, useState } from "react";
import { assert, beforeAll, describe, expect, it, vi } from "vitest";

import { i18nReady } from "../../i18n";
import type { MoraleStatus } from "../../store/generated/MoraleStatus";
import type {
  FixtureData,
  GameStateData,
  NewsArticle,
  PlayerData,
  TeamData,
} from "../../store/gameStore";
import type { BoardExpectationView } from "../../store/generated/BoardExpectationView";
import type { ManagerStanding } from "../../store/generated/ManagerStanding";
import {
  createConditionStatus,
  createSeasonContext,
  createSquadFitness,
} from "../../test-utils/factories";
import { tableOrderCases } from "../../test-utils/tableOrder";
import HomeTab from "./HomeTab";

beforeAll(async () => {
  await i18nReady;
});

const jobMocks = vi.hoisted(() => ({
  getAvailableJobs: vi.fn(),
  applyForJob: vi.fn(),
}));
vi.mock("../../services/jobService", () => jobMocks);

const squadMocks = vi.hoisted(() => ({
  getSquad: vi.fn().mockResolvedValue([]),
  getSquadFitness: vi.fn().mockResolvedValue(null),
}));
vi.mock("../../services/squadService", () => ({
  getSquad: squadMocks.getSquad,
  getMoraleBands: async () => {
    const bands: MoraleStatus[] = [];
    bands[50] = { label_key: "tactics.moraleLevels.veryGood", tone: "top", high: true, low: false };
    return bands;
  },
  getSquadFitness: squadMocks.getSquadFitness,
}));

const backendI18nMocks = vi.hoisted(() => ({
  resolveBoardObjective: vi.fn((value: unknown) => value),
  resolveMessage: vi.fn((value: unknown) => value),
  resolveNewsArticle: vi.fn((value: unknown) => value),
}));

vi.mock("../NextMatchDisplay", () => ({
  default: () => <div data-testid="next-match-display" />,
}));

const clubOvrMocks = vi.hoisted(() => ({
  useClubOvr: vi.fn((_teamId: string | null, _revision: string): number | null => 71),
}));
vi.mock("../../hooks/useClubOvr", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../hooks/useClubOvr")>()),
  useClubOvr: clubOvrMocks.useClubOvr,
}));

vi.mock("./HomeSquadOverviewCard", () => ({
  default: ({
    avgCondition,
    avgConditionTone,
    clubOvr,
    exhaustedCount,
  }: {
    avgCondition: number;
    avgConditionTone: string | null;
    clubOvr: number | null;
    exhaustedCount: number;
  }) => (
    <div data-testid="home-squad-overview">
      {`${avgCondition}|${clubOvr}|${exhaustedCount}|tone:${avgConditionTone}`}
    </div>
  ),
}));

vi.mock("./HomeUnavailablePlayersCard", () => ({
  default: ({ players }: { players: Array<{ full_name: string }> }) => (
    <div data-testid="home-unavailable-players">
      {players.map((player) => player.full_name).join(",")}
    </div>
  ),
}));

vi.mock("../../utils/backendI18n", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../utils/backendI18n")>()),
  resolveBoardObjective: backendI18nMocks.resolveBoardObjective,
  resolveMessage: backendI18nMocks.resolveMessage,
  resolveNewsArticle: backendI18nMocks.resolveNewsArticle,
}));

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    i18n: { language: "en" },
    t: (key: string, params?: Record<string, string | number>) => {
      if (key === "home.nextOpponent") return "Next Opponent";
      if (key.startsWith("common.ordinal.place.")) return `Place ${params?.n}`;
      if (key === "home.noUpcomingOpponent") return "No upcoming league fixture.";
      if (key === "home.leagueDigest") return "League Digest";
      if (key === "home.noLeagueDigest") return "No league digest yet.";
      if (key === "dashboard.news") return "News";
      if (key === "dashboard.schedule") return "Schedule";
      if (key === "common.matchday") return `Matchday ${params?.n}`;
      if (key === "season.friendly") return "Friendly";
      if (key === "home.home") return "Home";
      if (key === "home.away") return "Away";
      if (key === "home.pointsShort") return `${params?.points} pts`;
      if (key === "home.objectivesMet") return `${params?.done}/${params?.total} objectives met`;
      if (key === "news.categories.LeagueRoundup") return "League Roundup";
      if (key === "news.categories.StandingsUpdate") return "Standings";
      return key;
    },
  }),
}));

const STANDING: ManagerStanding = {
  board: "satisfied",
  fans: "behind",
  warning: "none",
  warning_cause: "results",
  demands: { met: 0, total: 1, wage_budget_kept: null },
  objectives: "current_target",
};

/** 5th or 53 points, the club 8th and off course. */
const EXPECTATION: BoardExpectationView = {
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
  pressure: { results: -6, finance: 0, review: 0, drift: 0, cause: "results" },
};

type BoardProps = "managerStanding" | "boardExpectation" | "boardSettled";

/** Home as the dashboard draws it, the board's answers still to come unless given. */
function Home({
  managerStanding = null,
  boardExpectation = null,
  boardSettled = false,
  ...props
}: Omit<ComponentProps<typeof HomeTab>, BoardProps> &
  Partial<Pick<ComponentProps<typeof HomeTab>, BoardProps>>) {
  return (
    <HomeTab
      {...props}
      managerStanding={managerStanding}
      boardExpectation={boardExpectation}
      boardSettled={boardSettled}
    />
  );
}

function createTeam(overrides: Partial<TeamData> = {}): TeamData {
  return {
    id: "team-1",
    name: "Alpha FC",
    short_name: "ALP",
    country: "BR",
    city: "Rio",
    stadium_name: "Alpha Arena",
    stadium_capacity: 50000,
    finance: 0,
    manager_id: "manager-1",
    reputation: 50,
    wage_budget: 0,
    transfer_budget: 0,
    season_income: 0,
    season_expenses: 0,
    formation: "4-4-2",
    play_style: "Balanced",
    training_focus: "Physical",
    training_intensity: "Medium",
    training_schedule: "Balanced",
    founded_year: 1900,
    colors: {
      primary: "#111111",
      secondary: "#ffffff",
    },
    starting_xi_ids: [],
    match_roles: {
      captain: null,
      vice_captain: null,
      penalty_taker: null,
      free_kick_taker: null,
      corner_taker: null,
    },
    form: [],
    history: [],
    ...overrides,
  };
}

function createPlayer(overrides: Partial<PlayerData> = {}): PlayerData {
  return {
    id: "player-1",
    match_name: "J. Smith",
    full_name: "John Smith",
    date_of_birth: "2000-01-01",
    nationality: "BR",
    position: "Forward",
    natural_position: "Forward",
    alternate_positions: [],
    training_focus: null,
    attributes: {
      pace: 10,
      stamina: 10,
      strength: 10,
      agility: 10,
      passing: 10,
      shooting: 10,
      tackling: 10,
      dribbling: 10,
      defending: 10,
      positioning: 10,
      vision: 10,
      decisions: 10,
      composure: 10,
      aggression: 10,
      teamwork: 10,
      leadership: 10,
      handling: 10,
      reflexes: 10,
      aerial: 10,
    },
    condition: 80,
    morale: 80,
    injury: null,
    team_id: "team-1",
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
    ovr: 1,
    ...overrides,
  };
}

function createFixture(overrides: Partial<FixtureData> = {}): FixtureData {
  return {
    competitive: true,
    advancing_team_id: null,
    id: "fixture-1",
    matchday: 2,
    date: "2025-01-12",
    home_team_id: "team-1",
    away_team_id: "team-2",
    competition: "League",
    status: "Scheduled",
    result: null,
    ...overrides,
  };
}

function createNewsArticle(overrides: Partial<NewsArticle> = {}): NewsArticle {
  return {
    id: "news-1",
    headline: "Headline",
    body: "Body",
    source: "OpenFoot Times",
    date: "2025-01-10",
    category: "LeagueRoundup",
    team_ids: [],
    player_ids: [],
    match_score: null,
    read: false,
    ...overrides,
  };
}

function createGameState(overrides: Partial<GameStateData> = {}): GameStateData {
  return {
    season_context: createSeasonContext(),
    clock: {
      current_date: "2025-01-20T00:00:00Z",
      start_date: "2025-01-01T00:00:00Z",
    },
    manager: {
      display_name: "Jane Doe",
      id: "manager-1",
      first_name: "Jane",
      last_name: "Doe",
      date_of_birth: "1980-01-01",
      nationality: "BR",
      reputation: 50,
      satisfaction: 50,
      fan_approval: 50,
      team_id: "team-1",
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
    teams: [
      createTeam(),
      createTeam({
        id: "team-2",
        name: "Beta FC",
        short_name: "BET",
        form: ["W", "D", "W"],
      }),
    ],
    players: [createPlayer()],
    staff: [],
    messages: [],
    news: [],
    league: {
      id: "league-1",
      name: "League",
      season: 1,
      fixtures: [createFixture()],
      standings: [
        {
          team_id: "team-2",
          played: 1,
          won: 1,
          drawn: 0,
          lost: 0,
          goals_for: 2,
          goals_against: 0,
          points: 3,
        },
        {
          team_id: "team-1",
          played: 1,
          won: 0,
          drawn: 0,
          lost: 1,
          goals_for: 0,
          goals_against: 2,
          points: 0,
        },
      ],
    },
    scouting_assignments: [],
    board_objectives: [],
    ...overrides,
  };
}

describe("HomeTab", (): void => {
  /** Given a first hire, when Home switches to the club layout, then the hire stays visible. */
  it("keeps the hire message when Home shows the new club", async () => {
    const clubless = createGameState();
    clubless.manager.team_id = null;
    jobMocks.getAvailableJobs
      .mockResolvedValueOnce([
        {
          team_id: "team-1",
          team_name: "Alpha FC",
          city: "London",
          reputation: 500,
          last_league_position: null,
        },
      ])
      .mockResolvedValue([]);
    jobMocks.applyForJob.mockResolvedValue({ result: "hired", game: createGameState() });
    function Dashboard() {
      const [game, setGame] = useState(clubless);
      return <Home gameState={game} onGameUpdate={setGame} visitedOnboardingTabs={new Set()} />;
    }

    render(<Dashboard />);
    fireEvent.click(await screen.findByRole("button", { name: "jobs.applyButton" }));

    expect(await screen.findByTestId("next-match-display")).toBeInTheDocument();
    expect(await screen.findByText("jobs.noJobs")).toBeInTheDocument();
    expect(screen.getByText("jobs.hired")).toHaveAttribute("role", "status");
    expect(jobMocks.getAvailableJobs).toHaveBeenCalledTimes(2);
  });

  /** Given a table marking 50 high, when the squad arrives, then the card uses that exact entry. */
  it("selects and labels from the same server table", async () => {
    const players = [createPlayer({ morale: 50, full_name: "Test Forward" })];
    squadMocks.getSquad.mockResolvedValueOnce(players);
    render(
      <Home gameState={createGameState({ players })} visitedOnboardingTabs={new Set<string>()} />,
    );
    expect(await screen.findByTitle("common.morale · 50 · Very Good")).toHaveClass("text-tone-top");
  });

  /** Given a league fixture, when Home opens, then both clubs show their table positions without moving the stored rows. */
  it.each(tableOrderCases())("uses $rule for both clubs", ({ standings, order }) => {
    const game = createGameState({ season_context: createSeasonContext({ phase: "InSeason" }) });
    assert(game.league);
    game.league.standings = standings;

    render(<Home gameState={game} visitedOnboardingTabs={new Set<string>()} />);

    expect(screen.getByText(`Place ${order.indexOf("Alpha FC") + 1}`)).toBeInTheDocument();
    expect(screen.getByText(`#${order.indexOf("Beta FC") + 1}`)).toBeInTheDocument();
    expect(standings.map((row) => row.team_id)).toEqual(["team-2", "team-1"]);
  });

  it("resolves latest news articles before rendering the home widget", (): void => {
    backendI18nMocks.resolveNewsArticle.mockImplementationOnce((value: unknown) => ({
      ...(value as NewsArticle),
      headline: "Resolved headline",
      source: "Resolved source",
    }));

    render(
      <Home
        gameState={createGameState({
          news: [
            createNewsArticle({
              id: "news-resolve-1",
              headline: "Fallback headline",
              source: "Fallback source",
              category: "SeasonPreview",
              date: "2025-01-16",
            }),
          ],
        })}
        visitedOnboardingTabs={new Set<string>()}
      />,
    );

    expect(backendI18nMocks.resolveNewsArticle).toHaveBeenNthCalledWith(
      1,
      expect.objectContaining({ id: "news-resolve-1" }),
      0,
      expect.any(Array),
    );
    expect(screen.getByText("Resolved headline")).toBeInTheDocument();
    expect(screen.getByText(/Resolved source/)).toBeInTheDocument();
  });

  /**
   * Given a World Cup announced for a kick-off months away, when Home opens before that day,
   * then its latest news leaves the announcement out.
   */
  it("keeps news dated for a later day off the home widget", (): void => {
    render(
      <Home
        gameState={createGameState({
          news: [
            createNewsArticle({
              id: "today",
              headline: "Out today",
              category: "Editorial",
              date: "2025-01-20",
            }),
            createNewsArticle({
              id: "kickoff",
              headline: "World Cup begins",
              category: "Editorial",
              date: "2025-06-01",
            }),
          ],
        })}
        visitedOnboardingTabs={new Set<string>()}
      />,
    );

    expect(screen.getByText("Out today")).toBeInTheDocument();
    expect(screen.queryByText("World Cup begins")).not.toBeInTheDocument();
  });

  it("renders the next opponent and league digest widgets when data is available", (): void => {
    render(
      <Home
        gameState={createGameState({
          news: [
            createNewsArticle({
              id: "digest-1",
              headline: "Standings headline",
              category: "StandingsUpdate",
              date: "2025-01-15",
            }),
          ],
        })}
        visitedOnboardingTabs={new Set<string>()}
      />,
    );

    expect(screen.getByText("Next Opponent")).toBeInTheDocument();
    expect(screen.getByText("Beta FC")).toBeInTheDocument();
    expect(screen.getByText("League Digest")).toBeInTheDocument();
    expect(screen.getAllByText("Standings headline").length).toBeGreaterThan(0);
  });

  it("renders widget empty states when opponent and digest data are unavailable", (): void => {
    render(
      <Home
        gameState={createGameState({
          league: {
            id: "league-1",
            name: "League",
            season: 1,
            fixtures: [],
            standings: [],
          },
          news: [],
        })}
        visitedOnboardingTabs={new Set<string>()}
      />,
    );

    expect(screen.getByText("No upcoming league fixture.")).toBeInTheDocument();
    expect(screen.getByText("No league digest yet.")).toBeInTheDocument();
  });

  // Given a season set from a mandate whose four rows read three met (place, points, wins
  //       milestone) and one not (the wage budget), and the backend counting the season target
  //       alone, met, with the wage budget apart and not kept
  // When Home shows the board's objectives
  // Then the count is the backend's, 1/1: the place and the points are one demand, the wins a
  //      milestone and the wage budget its own line, so the screen never says 3/4 (#1514;
  //      maintainer ruling, 23 Dec)
  it("counts the board's demands as the backend does, not the rows", async () => {
    const managerStanding: ManagerStanding = {
      ...STANDING,
      demands: { met: 1, total: 1, wage_budget_kept: false },
    };
    const row = (id: string, objective_type: string, met: boolean) => ({
      id,
      description: id,
      target: 1,
      objective_type,
      met,
    });
    render(
      <Home
        gameState={createGameState({
          board_objectives: [
            row("obj_position", "LeaguePosition", true),
            row("obj_points", "LeaguePoints", true),
            row("obj_wins", "Wins", true),
            row("obj_finance", "FinancialStability", false),
          ],
        })}
        visitedOnboardingTabs={new Set()}
        managerStanding={managerStanding}
      />,
    );

    expect(await screen.findByText("1/1 objectives met")).toBeInTheDocument();
    expect(screen.queryByText("3/4 objectives met")).not.toBeInTheDocument();
    expect(screen.getByText("home.board.wageBudgetOverspent")).toBeInTheDocument();
  });

  // Given the board's expectation from the backend: 5th or 53 points, the club 8th, off course
  // When Home is drawn
  // Then the board's card shows that target and the guard's verdict, with no older objectives
  it("shows the board's target and verdict from the backend", async () => {
    render(
      <Home
        gameState={createGameState()}
        visitedOnboardingTabs={new Set()}
        boardExpectation={EXPECTATION}
      />,
    );

    expect(await screen.findByText("home.board.targetPlace")).toBeInTheDocument();
    expect(screen.getByText("home.board.offCourse")).toBeInTheDocument();
  });

  // Given a manager between clubs, with the last club's objectives still on record
  // When Home is drawn
  // Then there is no board card: there is no board
  it("draws no board card for a manager without a club", async () => {
    const state = createGameState();
    render(
      <Home
        gameState={{
          ...state,
          manager: { ...state.manager, team_id: null },
          board_objectives: [
            {
              id: "obj_points",
              description: "obj_points",
              target: 52,
              objective_type: "LeaguePoints",
              met: false,
            },
          ],
        }}
        visitedOnboardingTabs={new Set()}
        managerStanding={STANDING}
        boardExpectation={EXPECTATION}
      />,
    );

    expect(screen.queryByRole("region", { name: "home.boardObjectives" })).not.toBeInTheDocument();
    expect(screen.queryByText("obj_points")).not.toBeInTheDocument();
  });

  // Given the backend's fitness summary for the squad (45 on average, four exhausted of whom one
  //       is critical)
  // When Home shows the squad overview
  // Then it shows those figures: the average and the exhausted count (four, not the one critical)
  //      are the backend's, not a sum the screen makes over the players it holds.
  it("shows the squad fitness the backend reports", async () => {
    squadMocks.getSquadFitness.mockResolvedValueOnce(
      createSquadFitness({ average_condition: 45, exhausted_count: 4, critical_count: 1 }),
    );
    render(<Home gameState={createGameState()} visitedOnboardingTabs={new Set()} />);
    await waitFor(() => expect(screen.getByTestId("home-squad-overview")).toHaveTextContent("45|"));
    expect(screen.getByTestId("home-squad-overview")).toHaveTextContent("45|71|4");
  });

  // Given the backend's summary painting an average of 90 critical (the band rule is the
  //       backend's, the fixture contradicts the number on purpose)
  // When Home shows the squad overview
  // Then the card is given the backend's tone for the average, not one picked from 90.
  it("gives the squad overview the backend's tone for the average", async () => {
    squadMocks.getSquadFitness.mockResolvedValueOnce(
      createSquadFitness({
        average_condition: 90,
        average_status: createConditionStatus("Critical"),
      }),
    );
    render(<Home gameState={createGameState()} visitedOnboardingTabs={new Set()} />);
    await waitFor(() =>
      expect(screen.getByTestId("home-squad-overview")).toHaveTextContent("90|71|0|tone:bad"),
    );
  });

  // Given the backend has not answered yet (or has no healthy first-team player to average)
  // When Home shows the squad overview
  // Then the average is absent (null), not an invented 0.
  it("has no average condition until the backend gives one", async () => {
    squadMocks.getSquadFitness.mockResolvedValueOnce(
      createSquadFitness({ players: 0, average_condition: null }),
    );
    render(<Home gameState={createGameState()} visitedOnboardingTabs={new Set()} />);

    expect(screen.getByTestId("home-squad-overview")).toHaveTextContent("null|");
    await waitFor(() => expect(squadMocks.getSquadFitness).toHaveBeenCalled());
    expect(screen.getByTestId("home-squad-overview")).toHaveTextContent("null|");
  });

  // Given a first team whose players' ratings average 40, and a backend that rates the club 58
  // When Home shows the squad overview
  // Then it shows the backend's Club OVR for the manager's club, the number its club card shows,
  //      not an average worked out from the roster here
  it("shows the club's Club OVR from the backend, not the roster's average", async () => {
    clubOvrMocks.useClubOvr.mockReturnValue(58);
    const players = [createPlayer({ id: "senior-1", ovr: 40 })];
    const gameState = createGameState({ players });
    render(<Home gameState={gameState} visitedOnboardingTabs={new Set<string>()} />);

    await waitFor(() =>
      expect(screen.getByTestId("home-squad-overview")).toHaveTextContent(/^[^|]*\|58\|/),
    );
    expect(clubOvrMocks.useClubOvr).toHaveBeenCalledWith(
      gameState.manager.team_id,
      expect.any(String),
    );
    clubOvrMocks.useClubOvr.mockReturnValue(71);
  });

  // Given Home showing the club's Club OVR
  // When a write on the same day (an agent changing the formation) moves the game's revision
  // Then Home asks for the rating again under a new key, so it never keeps the old club's number
  it("asks for the Club OVR again after a same-day write", () => {
    const gameState = { ...createGameState(), revision: 1 };
    const { rerender } = render(
      <Home gameState={gameState} visitedOnboardingTabs={new Set<string>()} />,
    );
    const keyBefore = clubOvrMocks.useClubOvr.mock.lastCall?.[1];

    rerender(
      <Home gameState={{ ...gameState, revision: 2 }} visitedOnboardingTabs={new Set<string>()} />,
    );

    expect(clubOvrMocks.useClubOvr.mock.lastCall?.[1]).not.toBe(keyBefore);
  });

  it("keeps youth academy players out of first-team home summaries", async () => {
    squadMocks.getSquadFitness.mockResolvedValueOnce(
      createSquadFitness({ players: 1, average_condition: 80 }),
    );
    const players = [
      createPlayer({
        id: "senior-1",
        full_name: "Senior Starter",
        condition: 80,
        injury: {
          name: "hamstring_strain",
          days_remaining: 5,
        },
      }),
      createPlayer({
        id: "youth-1",
        full_name: "Youth Prospect",
        condition: 10,
        injury: {
          name: "ankle_sprain",
          days_remaining: 14,
        },
        squad_role: "Youth",
      }),
    ];
    squadMocks.getSquad.mockResolvedValueOnce(players);
    render(
      <Home gameState={createGameState({ players })} visitedOnboardingTabs={new Set<string>()} />,
    );

    await waitFor(() =>
      expect(screen.getByTestId("home-squad-overview")).toHaveTextContent("80|71|0"),
    );
    expect(screen.getByTestId("home-unavailable-players")).toHaveTextContent("Senior Starter");
    expect(screen.getByTestId("home-unavailable-players")).not.toHaveTextContent("Youth Prospect");
  });

  // Regression: HomeTab sorted gameState.news and league.standings IN PLACE
  // during render — a mutation of the Zustand store's arrays that silently
  // reordered them for every other consumer.
  it("does not mutate the store's news or standings arrays when rendering", (): void => {
    const gameState = createGameState({
      news: [
        createNewsArticle({ id: "news-old", date: "2025-01-10" }),
        createNewsArticle({ id: "news-new", date: "2025-01-18" }),
      ],
      league: {
        id: "league-1",
        name: "League",
        season: 1,
        fixtures: [createFixture()],
        // Stored deliberately NOT in table order: an in-place sort would
        // move team-2 (3 pts) to the front.
        standings: [
          {
            team_id: "team-1",
            played: 1,
            won: 0,
            drawn: 0,
            lost: 1,
            goals_for: 0,
            goals_against: 2,
            points: 0,
          },
          {
            team_id: "team-2",
            played: 1,
            won: 1,
            drawn: 0,
            lost: 0,
            goals_for: 2,
            goals_against: 0,
            points: 3,
          },
        ],
      },
    });
    const newsBefore = gameState.news;
    const standingsBefore = gameState.league!.standings;
    const newsOrder = newsBefore.map((article) => article.id);
    const standingsOrder = standingsBefore.map((entry) => entry.team_id);

    render(<Home gameState={gameState} visitedOnboardingTabs={new Set<string>()} />);

    expect(gameState.news).toBe(newsBefore);
    expect(gameState.news.map((article) => article.id)).toEqual(newsOrder);
    expect(gameState.league!.standings).toBe(standingsBefore);
    expect(gameState.league!.standings.map((entry) => entry.team_id)).toEqual(standingsOrder);
  });
});
