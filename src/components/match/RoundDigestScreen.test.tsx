import { invoke } from "@tauri-apps/api/core";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import RoundDigestScreen from "./RoundDigestScreen";
import type { GameStateData } from "../../store/gameStore";
import type { CompactMatchReportData } from "../../store/types";
import { createPlayer, defaultTeamTraining } from "../../test-utils/factories";
import type { MatchSnapshot, RoundSummary } from "./types";
import { namedReport } from "../../test-utils/matchReport";
import { emptyTeamStats } from "../../test-utils/teamStats";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, params?: Record<string, string | number>) => {
      if (key === "schedule.matchday") return `Matchday ${params?.number}`;
      if (key === "match.assist") return `assist: ${params?.name}`;
      if (key === "match.subFor") return `for ${params?.name}`;
      if (key === "tournaments.competitions.firstDivision")
        return `${params?.country} Erste Division`;
      if (key === "tournaments.competitions.nationalCup") return `${params?.country} Pokal`;
      if (key === "nations.de") return "Deutschland";
      if (key === "match.cupPenalties") return `penalties ${params?.home}-${params?.away}`;
      return key;
    },
  }),
}));

// Only the two visual components are stubbed; Dialog is the real shell, since its keyboard
// behaviour is what the details-modal tests below assert.
vi.mock("../ui", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../ui")>()),
  Badge: ({ children }: { children: React.ReactNode }) => <span>{children}</span>,
  TeamLogo: ({ team }: { team: { name?: string; short_name?: string } }) => (
    <span>{team?.short_name ?? team?.name}</span>
  ),
}));

vi.mock("./PostMatchHelpers", () => ({
  QuickStat: ({
    label,
    home,
    away,
  }: {
    label: string;
    home: string | number;
    away: string | number;
  }) => (
    <div>
      {label}: {home} – {away}
    </div>
  ),
}));

vi.mock("./helpers", () => ({
  getEventTypeLabel: (type: string) => type,
  getEventDisplay: () => ({ icon: "⚽", color: "text-green-500" }),
  makeTeamFallback: (name: string) => ({ name, short_name: name.slice(0, 3) }),
}));

function makeSnapshot(): MatchSnapshot {
  return {
    phase: "FullTime",
    current_minute: 90,
    home_score: 2,
    away_score: 1,
    possession: "Home",
    ball_zone: "Midfield",
    home_team: {
      id: "team1",
      name: "Alpha FC",
      formation: "4-4-2",
      play_style: "Balanced",
      players: [],
    },
    away_team: {
      id: "team2",
      name: "Beta FC",
      formation: "4-4-2",
      play_style: "Balanced",
      players: [],
    },
    home_bench: [],
    away_bench: [],
    home_possession_pct: 55,
    away_possession_pct: 45,
    events: [],
    home_subs_made: 0,
    away_subs_made: 0,
    max_subs: 5,
    home_set_pieces: {
      free_kick_taker: null,
      corner_taker: null,
      penalty_taker: null,
      captain: null,
    },
    away_set_pieces: {
      free_kick_taker: null,
      corner_taker: null,
      penalty_taker: null,
      captain: null,
    },
    substitutions: [],
    allows_extra_time: false,
    home_stats: emptyTeamStats(),
    away_stats: emptyTeamStats(),
    home_yellows: {},
    away_yellows: {},
    sent_off: [],
    injured_off: [],
  };
}

function makeGameState(): GameStateData {
  return {
    career_token: 7,
    clock: { current_date: "2026-08-10", start_date: "2026-08-01" },
    manager: {
      id: "mgr1",
      first_name: "Test",
      last_name: "Manager",
      date_of_birth: "1980-01-01",
      nationality: "GB",
      reputation: 50,
      satisfaction: 50,
      fan_approval: 50,
      team_id: "team1",
      career_stats: {
        matches_managed: 1,
        wins: 1,
        draws: 0,
        losses: 0,
        trophies: 0,
        best_finish: null,
      },
      career_history: [],
    },
    teams: [
      {
        id: "team1",
        name: "Alpha FC",
        short_name: "ALP",
        country: "England",
        city: "Alpha",
        stadium_name: "Alpha Park",
        stadium_capacity: 20000,
        finance: 1000000,
        manager_id: "mgr1",
        reputation: 50,
        wage_budget: 100000,
        transfer_budget: 500000,
        season_income: 0,
        season_expenses: 0,
        formation: "4-4-2",
        play_style: "Balanced",
        ...defaultTeamTraining,
        founded_year: 1900,
        colors: { primary: "#00ff00", secondary: "#ffffff" },
        starting_xi_ids: [],
        form: [],
        history: [],
      },
      {
        id: "team2",
        name: "Beta FC",
        short_name: "BET",
        country: "England",
        city: "Beta",
        stadium_name: "Beta Park",
        stadium_capacity: 20000,
        finance: 1000000,
        manager_id: null,
        reputation: 50,
        wage_budget: 100000,
        transfer_budget: 500000,
        season_income: 0,
        season_expenses: 0,
        formation: "4-4-2",
        play_style: "Balanced",
        ...defaultTeamTraining,
        founded_year: 1900,
        colors: { primary: "#0000ff", secondary: "#ffffff" },
        starting_xi_ids: [],
        form: [],
        history: [],
      },
      {
        id: "team3",
        name: "Gamma FC",
        short_name: "GAM",
        country: "England",
        city: "Gamma",
        stadium_name: "Gamma Park",
        stadium_capacity: 20000,
        finance: 1000000,
        manager_id: null,
        reputation: 60,
        wage_budget: 100000,
        transfer_budget: 500000,
        season_income: 0,
        season_expenses: 0,
        formation: "4-4-2",
        play_style: "Balanced",
        ...defaultTeamTraining,
        founded_year: 1900,
        colors: { primary: "#ff0000", secondary: "#ffffff" },
        starting_xi_ids: [],
        form: [],
        history: [],
      },
    ],
    players: [],
    staff: [],
    messages: [],
    news: [],
    league: {
      id: "league1",
      name: "Test League",
      fixtures: [
        {
          id: "fix2",
          competition: "League" as const,
          home_team_id: "team3",
          away_team_id: "team2",
          date: "2026-08-10",
          status: "Completed" as const,
          result: {
            home_goals: 3,
            away_goals: 0,
            home_scorers: [],
            away_scorers: [],
            report: null,
          },
          round: 1,
          matchday: 1,
        },
      ],
    },
    scouting_assignments: [],
    board_objectives: [],
  } as unknown as GameStateData;
}

function makeRoundSummary(): RoundSummary {
  return {
    matchday: 1,
    is_complete: true,
    pending_fixture_count: 0,
    completed_results: [
      {
        fixture_id: "fix1",
        home_team_id: "team1",
        home_team_name: "Alpha FC",
        away_team_id: "team2",
        away_team_name: "Beta FC",
        home_goals: 2,
        away_goals: 1,
      },
      {
        fixture_id: "fix2",
        home_team_id: "team3",
        home_team_name: "Gamma FC",
        away_team_id: "team2",
        away_team_name: "Beta FC",
        home_goals: 3,
        away_goals: 0,
      },
    ],
    standings_delta: [
      {
        team_id: "team1",
        team_name: "Alpha FC",
        previous_position: 3,
        current_position: 1,
        points: 3,
        points_delta: 3,
      },
      {
        team_id: "team3",
        team_name: "Gamma FC",
        previous_position: 1,
        current_position: 2,
        points: 3,
        points_delta: 3,
      },
    ],
    top_scorer_delta: [
      {
        player_id: "p1",
        player_name: "Alice",
        team_id: "team1",
        previous_rank: 2,
        current_rank: 1,
        previous_goals: 0,
        current_goals: 1,
      },
    ],
    notable_upset: null,
  };
}

const defaultProps = {
  snapshot: makeSnapshot(),
  gameState: makeGameState(),
  currentFixture: {
    id: "fix1",
    competition: "League" as const,
    competitive: true,
    advancing_team_id: null,
    home_team_id: "team1",
    away_team_id: "team2",
    date: "2026-08-10",
    status: "Completed" as const,
    result: {
      home_goals: 2,
      away_goals: 1,
      home_scorers: [],
      away_scorers: [],
      report: null,
    },
    round: 1,
    matchday: 1,
  },
  userResult: "win" as const,
  roundSummary: makeRoundSummary(),
  onPressConference: vi.fn(),
  onFinish: vi.fn(),
};

const mockedInvoke = vi.mocked(invoke);

beforeEach(() => {
  mockedInvoke.mockReset();
});

describe("RoundDigestScreen", () => {
  it("renders the matchday heading and league name for a league fixture", () => {
    render(<RoundDigestScreen {...defaultProps} />);

    expect(screen.getByText(/Matchday 1/)).toBeInTheDocument();
    expect(screen.getByText("match.roundSummary")).toBeInTheDocument();
  });

  /**
   * Given a league stored under its English template name, and the competition carrying that name
   *       with its name key and country
   * When the digest heading is drawn
   * Then the league is named as the player's language names it, not by the stored English name.
   */
  it("names the league in the heading through its name key", () => {
    const base = makeGameState();
    const gameState: GameStateData = {
      ...base,
      league: { ...base.league!, name: "Germany First Division" },
      competitions: [
        {
          ...base.league!,
          name: "Germany First Division",
          name_key: "tournaments.competitions.firstDivision",
          country_id: "DE",
        },
      ],
    };

    render(<RoundDigestScreen {...defaultProps} gameState={gameState} />);

    expect(screen.getByText("Matchday 1 — Deutschland Erste Division")).toBeInTheDocument();
    expect(screen.queryByText(/Germany First Division/)).not.toBeInTheDocument();
  });

  /** Given a German keyed cup, when its round is shown in the digest, then the heading is localized. */
  it("shows the localized cup heading in the digest", () => {
    const base = makeGameState();
    const gameState: GameStateData = {
      ...base,
      competitions: [
        {
          ...base.league!,
          id: "cup-de",
          name: "Germany National Cup",
          name_key: "tournaments.competitions.nationalCup",
          country_id: "DE",
        },
      ],
    };
    render(
      <RoundDigestScreen
        {...defaultProps}
        gameState={gameState}
        cupRoundSummaries={[
          {
            competition_id: "cup-de",
            competition_name: "Germany National Cup",
            round_name: "",
            round_stage: null,
            is_complete: true,
            pending_fixture_count: 0,
            results: [],
          },
        ]}
      />,
    );
    expect(screen.getByRole("heading", { name: "Deutschland Pokal" })).toBeInTheDocument();
  });

  it("renders the hero result card with score and win badge", () => {
    render(<RoundDigestScreen {...defaultProps} />);

    expect(screen.getByText("match.yourResult")).toBeInTheDocument();
    expect(screen.getByText("match.victory")).toBeInTheDocument();
    expect(screen.getAllByText("Alpha FC").length).toBeGreaterThan(0);
    expect(screen.getAllByText("Beta FC").length).toBeGreaterThan(0);
  });

  /**
   * Given a cup tie of the club, drawn 1-1 and won 5-4 on penalties
   * When the digest is drawn
   * Then the result card says it was won and how, not that it was drawn
   */
  it("shows a tie won on penalties as a victory, with the shootout's score", () => {
    const snapshot = {
      ...defaultProps.snapshot,
      home_score: 1,
      away_score: 1,
      penalty_shootout: {
        home_taken: 5,
        away_taken: 5,
        home_scored: 5,
        away_scored: 4,
        sudden_death: false,
      },
    };

    render(<RoundDigestScreen {...defaultProps} snapshot={snapshot} />);

    expect(screen.getByText("match.victory")).toBeInTheDocument();
    expect(screen.queryByText("match.draw")).not.toBeInTheDocument();
    expect(screen.getByText("penalties 5-4")).toBeInTheDocument();
  });

  it("renders the standings and top scorers for a league fixture", () => {
    render(<RoundDigestScreen {...defaultProps} />);

    expect(screen.getByText("tournaments.leagueTable")).toBeInTheDocument();
    expect(screen.getByText("tournaments.topScorers")).toBeInTheDocument();
    expect(screen.getByText("Alice")).toBeInTheDocument();
  });

  it("does not render standings or top scorers for a friendly", () => {
    render(<RoundDigestScreen {...defaultProps} roundSummary={null} />);

    expect(screen.queryByText("tournaments.leagueTable")).not.toBeInTheDocument();
    expect(screen.queryByText("tournaments.topScorers")).not.toBeInTheDocument();
    expect(screen.getAllByText("match.otherMatches").length).toBeGreaterThan(0);
  });

  /**
   * Given a cup day on which the user's league also played (the backend sent that league round)
   * When the digest shows the match the user played, a cup tie that is not in the league round
   * Then it shows the cup result, and the league round and table beneath it as "elsewhere in your
   *      league", with no league position beside the cup result.
   */
  it("shows a cup result with the league round and table elsewhere in the league", () => {
    const cupTie = {
      ...defaultProps.currentFixture,
      id: "cup-tie",
      competition: "Cup" as const,
    };

    render(<RoundDigestScreen {...defaultProps} currentFixture={cupTie} />);

    expect(screen.getByText("match.yourResult")).toBeInTheDocument();
    expect(screen.getByText("match.elsewhereInYourLeague")).toBeInTheDocument();
    expect(screen.getByText("tournaments.leagueTable")).toBeInTheDocument();
    expect(screen.queryByText(/match\.pts/)).not.toBeInTheDocument();
    expect(screen.queryByText("match.roundSummary")).not.toBeInTheDocument();
  });

  /** A second match of the same day and kind as `fixture`, played. */
  const playedBeside = <F extends object>(fixture: F, id: string) => ({
    ...fixture,
    id,
    home_team_id: "team3",
    away_team_id: "team2",
    result: { home_goals: 4, away_goals: 0, home_scorers: [], away_scorers: [], report: null },
  });

  /**
   * Given a friendly, and another played the same day in the manager's league
   * When the digest is shown
   * Then the other friendly is listed.
   */
  it("lists the day's other friendlies", () => {
    const base = makeGameState();
    const friendly = {
      ...defaultProps.currentFixture,
      id: "friendly-own",
      competition: "Friendly" as const,
      competitive: false,
    };
    const other = playedBeside(friendly, "friendly-other");
    const gameState: GameStateData = {
      ...base,
      league: { ...base.league!, fixtures: [friendly, other] },
    };

    render(
      <RoundDigestScreen
        {...defaultProps}
        gameState={gameState}
        currentFixture={friendly}
        roundSummary={null}
      />,
    );

    expect(screen.getByText("Gamma FC 4 – 0 Beta FC")).toBeInTheDocument();
  });

  /**
   * Given a friendly cup, which is not the manager's league, with another of its matches played the
   *       same day
   * When the digest is shown after the manager's match in it
   * Then that match is listed.
   */
  it("lists the other matches of a friendly cup the league does not hold", () => {
    const base = makeGameState();
    const tie = {
      ...defaultProps.currentFixture,
      id: "friendly-cup-own",
      competition: "FriendlyCup" as const,
      competitive: false,
    };
    const gameState: GameStateData = {
      ...base,
      competitions: [
        base.league!,
        {
          ...base.league!,
          id: "friendly-cup",
          fixtures: [tie, playedBeside(tie, "friendly-cup-other")],
        },
      ],
    };

    render(
      <RoundDigestScreen
        {...defaultProps}
        gameState={gameState}
        currentFixture={tie}
        roundSummary={null}
      />,
    );

    expect(screen.getByText("Gamma FC 4 – 0 Beta FC")).toBeInTheDocument();
    expect(screen.queryByText("match.otherMatchesUnavailable")).not.toBeInTheDocument();
  });

  /**
   * Given a cup tie the manager played, which the backend's cup summary lists
   * When the digest is shown
   * Then the cup section is the list of that day's ties: no second "other matches" panel, and
   *      nothing calls them unavailable.
   */
  it("leaves a cup day to the backend's cup summary", () => {
    const cupTie = {
      ...defaultProps.currentFixture,
      id: "cup-tie",
      competition: "Cup" as const,
    };

    render(
      <RoundDigestScreen
        {...defaultProps}
        currentFixture={cupTie}
        roundSummary={null}
        cupRoundSummaries={[
          {
            competition_id: "cup",
            competition_name: "National Cup",
            round_name: null,
            round_stage: null,
            is_complete: true,
            pending_fixture_count: 0,
            results: [
              {
                fixture_id: "cup-tie",
                home_team_id: "team1",
                home_team_name: "Alpha FC",
                away_team_id: "team2",
                away_team_name: "Beta FC",
                home_goals: 2,
                away_goals: 1,
                home_penalties: null,
                away_penalties: null,
                advancing_team_id: null,
                advancing_team_name: null,
              },
            ],
          },
        ]}
      />,
    );

    expect(screen.getByRole("heading", { name: "National Cup" })).toBeInTheDocument();
    expect(
      screen.queryByRole("heading", { level: 2, name: "match.otherMatches" }),
    ).not.toBeInTheDocument();
    expect(screen.queryByText("match.otherMatchesUnavailable")).not.toBeInTheDocument();
  });

  it("does not label the league round as elsewhere when the user played in it", () => {
    render(<RoundDigestScreen {...defaultProps} />);

    expect(screen.queryByText("match.elsewhereInYourLeague")).not.toBeInTheDocument();
  });

  it("renders position context with points when standings are available", () => {
    render(<RoundDigestScreen {...defaultProps} />);

    expect(screen.getByText(/match\.pts/)).toBeInTheDocument();
  });

  it("renders the notable upset card when one is present", () => {
    const summary = {
      ...makeRoundSummary(),
      notable_upset: {
        fixture_id: "fix3",
        favorite_team_id: "team3",
        favorite_team_name: "Gamma FC",
        favorite_strength: 80,
        underdog_team_id: "team2",
        underdog_team_name: "Beta FC",
        underdog_strength: 40,
        strength_gap: 40,
        home_goals: 1,
        away_goals: 0,
      },
    };

    render(<RoundDigestScreen {...defaultProps} roundSummary={summary} />);

    expect(screen.getByText("match.notableUpset")).toBeInTheDocument();
    expect(screen.getAllByText(/Beta FC/).length).toBeGreaterThan(0);
  });

  it("calls onPressConference when the press conference button is clicked", () => {
    const onPressConference = vi.fn();
    render(<RoundDigestScreen {...defaultProps} onPressConference={onPressConference} />);

    fireEvent.click(screen.getByText("match.pressConference"));
    expect(onPressConference).toHaveBeenCalledOnce();
  });

  it("calls onFinish when the skip button is clicked", () => {
    const onFinish = vi.fn();
    render(<RoundDigestScreen {...defaultProps} onFinish={onFinish} />);

    fireEvent.click(screen.getByText("match.skip"));
    expect(onFinish).toHaveBeenCalledOnce();
  });

  /** The report of the round's other match: the store holds that match without it. */
  const report: CompactMatchReportData = {
    total_minutes: 90,
    events: [
      { minute: 12, event_type: "Goal", side: "Home", player_id: "p9", secondary_player_id: null },
    ],
    home_stats: {
      possession_pct: 60,
      shots: 10,
      shots_on_target: 5,
      fouls: 8,
      corners: 4,
      yellow_cards: 1,
      red_cards: 0,
    },
    away_stats: {
      possession_pct: 40,
      shots: 5,
      shots_on_target: 2,
      fouls: 12,
      corners: 2,
      yellow_cards: 2,
      red_cards: 0,
    },
  };
  const reportSummary = "60-40 match.possession • 15 match.shots • 3 match.yellowCards";

  /**
   * Given a league round whose other match the store holds without its report
   * When the digest is shown
   * Then the report is read from the career on screen, by the league's id and the match's, and the
   *      card shows its statistics.
   */
  it("shows the statistics of the round's other match", async () => {
    mockedInvoke.mockResolvedValue(namedReport(report));

    render(<RoundDigestScreen {...defaultProps} />);

    expect(await screen.findByText(reportSummary)).toBeInTheDocument();
    expect(mockedInvoke.mock.calls).toEqual([
      ["get_match_report", { careerToken: 7, competitionId: "league1", fixtureId: "fix2" }],
    ]);
  });

  /**
   * Given a cup tie with another tie of the round played the same day, in a competition that is not
   *       the league
   * When the digest is shown
   * Then the other tie's report is read from the cup.
   */
  it("shows the statistics of another tie of the user's cup round", async () => {
    const base = makeGameState();
    const own = { ...defaultProps.currentFixture, id: "tie-own", competition: "Cup" as const };
    const other = playedBeside(own, "tie-other");
    mockedInvoke.mockResolvedValue(namedReport(report));

    render(
      <RoundDigestScreen
        {...defaultProps}
        roundSummary={null}
        currentFixture={own}
        gameState={{
          ...base,
          competitions: [{ ...base.league!, id: "cup", fixtures: [own, other] }],
        }}
      />,
    );

    expect(await screen.findByText(reportSummary)).toBeInTheDocument();
    expect(mockedInvoke.mock.calls).toEqual([
      ["get_match_report", { careerToken: 7, competitionId: "cup", fixtureId: "tie-other" }],
    ]);
  });

  /**
   * Given a friendly-cup match on a day the league also played, where another match of the cup and
   *       one of the league round carry the same id
   * When the digest is shown and the cup match's details are opened
   * Then each card shows its own match's statistics, and the details are the cup match's.
   */
  it("tells two matches with one id apart by their competition", async () => {
    const base = makeGameState();
    const own = {
      ...defaultProps.currentFixture,
      id: "friendly-cup-own",
      competition: "FriendlyCup" as const,
      competitive: false,
    };
    const sharesTheLeagueMatchsId = playedBeside(own, "fix2");
    mockedInvoke.mockImplementation(async (_command, args) =>
      (args as { competitionId: string }).competitionId === "league1"
        ? namedReport(report)
        : namedReport({ ...report, home_stats: { ...report.home_stats, shots: 30 } }),
    );

    render(
      <RoundDigestScreen
        {...defaultProps}
        currentFixture={own}
        gameState={{
          ...base,
          competitions: [
            { ...base.league!, id: "friendly-cup", fixtures: [own, sharesTheLeagueMatchsId] },
          ],
        }}
      />,
    );

    const cupStatistics = await screen.findByText(/35 match\.shots/);
    expect(screen.getByText(reportSummary)).toBeInTheDocument();

    const cupCard = cupStatistics.parentElement as HTMLElement;
    fireEvent.click(within(cupCard).getByRole("button", { name: "match.viewDetails" }));

    const details = within(screen.getByRole("dialog"));
    expect(details.getByText("Gamma FC 4 – 0 Beta FC")).toBeInTheDocument();
    expect(details.getByText("match.shots: 30 – 5")).toBeInTheDocument();
  });

  /**
   * Given a cup tie the backend's cup summary lists, with another tie of the round played the same
   *       day
   * When the digest is shown
   * Then the other tie is a row of that summary, and its report, which no card shows, is not read.
   */
  it("reads no report for a tie the cup summary already lists", async () => {
    const base = makeGameState();
    const own = { ...defaultProps.currentFixture, id: "tie-own", competition: "Cup" as const };
    const other = playedBeside(own, "tie-other");
    mockedInvoke.mockResolvedValue(namedReport(report));

    render(
      <RoundDigestScreen
        {...defaultProps}
        roundSummary={null}
        currentFixture={own}
        gameState={{
          ...base,
          competitions: [{ ...base.league!, id: "cup", fixtures: [own, other] }],
        }}
        cupRoundSummaries={[
          {
            competition_id: "cup",
            competition_name: "National Cup",
            round_name: null,
            round_stage: null,
            is_complete: true,
            pending_fixture_count: 0,
            results: [own, other].map((tie) => ({
              fixture_id: tie.id,
              home_team_id: tie.home_team_id,
              home_team_name: tie.home_team_id === "team1" ? "Alpha FC" : "Gamma FC",
              away_team_id: tie.away_team_id,
              away_team_name: "Beta FC",
              home_goals: tie.result.home_goals,
              away_goals: tie.result.away_goals,
              home_penalties: null,
              away_penalties: null,
              advancing_team_id: null,
              advancing_team_name: null,
            })),
          },
        ]}
      />,
    );
    await act(async () => undefined);

    expect(screen.getByText("Gamma FC 4 – 0 Beta FC")).toBeInTheDocument();
    expect(mockedInvoke).not.toHaveBeenCalled();
  });

  /**
   * Given a round whose other match's report cannot be read
   * When the digest is shown
   * Then the match keeps its score, with no statistics and no details to open.
   */
  it("lists the other match without statistics when its report cannot be read", async () => {
    const warned = vi.spyOn(console, "warn").mockImplementation(() => undefined);
    mockedInvoke.mockRejectedValue("be.error.liveMatch.fixtureNotFound");

    render(<RoundDigestScreen {...defaultProps} />);
    await act(async () => undefined);

    expect(screen.getByText(/3 – 0/)).toBeInTheDocument();
    expect(screen.queryByText("match.viewDetails")).not.toBeInTheDocument();
    expect(screen.queryByText(/match\.possession/)).not.toBeInTheDocument();
    warned.mockRestore();
  });

  /** Given a goal with an assist, when the digest opens it, then the card and details agree. */
  it("shows the card's scorers and the report's events and figures without a second read", async () => {
    const game = makeGameState();
    game.players = [
      createPlayer({ id: "p9", match_name: "J. Cruz" }),
      createPlayer({ id: "p8", match_name: "A. Costa" }),
    ];
    const result = game.league?.fixtures[0].result;
    if (!result) throw new Error("Missing round result");
    result.home_scorers = [{ player_id: "p9", minute: 12 }];
    mockedInvoke.mockResolvedValue(
      namedReport({ ...report, events: [{ ...report.events[0], secondary_player_id: "p8" }] }),
    );
    render(<RoundDigestScreen {...defaultProps} gameState={game} />);

    const open = await screen.findByRole("button", { name: "match.viewDetails" });
    expect(screen.getByText("J. Cruz 12'")).toBeInTheDocument();
    fireEvent.click(open);

    const dialog = screen.getByRole("dialog", { name: "match.matchDetails" });
    expect(dialog).toHaveTextContent("Gamma FC 3 – 0 Beta FC");
    expect(dialog).toHaveTextContent("J. Cruz (assist: A. Costa)");
    expect(dialog).toHaveTextContent("GAM");
    expect(dialog).toHaveTextContent("match.possession: 60% – 40%");
    expect(dialog).toHaveTextContent("J. Cruz 12'");
    expect(mockedInvoke).toHaveBeenCalledTimes(1);
  });

  it("opens and closes the other-match details modal", async () => {
    mockedInvoke.mockResolvedValue(namedReport(report));
    render(<RoundDigestScreen {...defaultProps} />);

    fireEvent.click(await screen.findByText("match.viewDetails"));

    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(screen.getByText("match.matchDetails")).toBeInTheDocument();
    expect(screen.getByText("12'")).toBeInTheDocument();

    fireEvent.click(screen.getByText("common.close"));

    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  /**
   * Given the other-match details dialog is open
   * When the player presses Escape
   * Then it closes and focus returns to the button that opened it.
   */
  it("closes the other-match details on Escape and gives focus back", async () => {
    mockedInvoke.mockResolvedValue(namedReport(report));
    render(<RoundDigestScreen {...defaultProps} />);
    const opener = await screen.findByText("match.viewDetails");
    opener.focus();
    fireEvent.click(opener);
    expect(screen.getByRole("dialog", { name: "match.matchDetails" })).toHaveFocus();

    fireEvent.keyDown(window, { key: "Escape" });

    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(opener).toHaveFocus();
  });
});
