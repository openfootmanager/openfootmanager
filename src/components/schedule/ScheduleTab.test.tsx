import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { assert, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";

import type { FixtureData, GameStateData } from "../../store/gameStore";
import type { MatchdayGroup, ScheduleSlice } from "../../services/scheduleService";
import { formatMatchDate } from "../../lib/dateFormatting";
import ScheduleTab from "./ScheduleTab";
import {
  createPlayer,
  createSeasonContext,
  createTeam as makeTeam,
} from "../../test-utils/factories";
import { matchReport, retiredName } from "../../test-utils/matchReport";
import { tableOrderCases } from "../../test-utils/tableOrder";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, params?: Record<string, string | number> | string) => {
      if (key === "nations.ar") return "Argentina";
      if (key === "tournaments.competitions.tierDivision" && params && typeof params === "object") {
        return `${params.country} Division ${params.tier}`;
      }
      if (key === "tournaments.competitions.phaseOpening") return "Opening tournament";
      if (key === "tournaments.competitions.phaseClosing") return "Closing tournament";
      if (key === "schedule.noLeague") return "No league";
      if (key === "schedule.fixtures") return "Fixtures";
      if (key === "schedule.standings") return "Standings";
      if (key === "schedule.international") return "International";
      if (key === "schedule.internationalDuty") return "On International Duty";
      if (key === "schedule.promotionZone") return "Promotion";
      if (key === "schedule.relegationZone") return "Relegation";
      if (key === "schedule.loadMore") return "Load more";
      if (key === "schedule.nextMatch") return "Next match";
      if (key === "schedule.movedFrom")
        return `Moved from ${(params as Record<string, string>)?.date}`;
      if (key === "schedule.noUpcoming") return "No upcoming fixtures.";
      if (key === "schedule.pastResults") return "Past results";
      if (key === "schedule.calendar.title") return "Calendar";
      if (key === "schedule.calendar.prevMonth") return "Previous month";
      if (key === "schedule.calendar.nextMonth") return "Next month";
      if (key === "schedule.season") return `Season ${(params as Record<string, number>)?.number}`;
      if (key === "tournaments.competitions.worldCup") return "Copa do Mundo 2026";
      if (key === "common.matchday") return `Matchday ${(params as Record<string, number>)?.n}`;
      if (key === "season.friendly") return "Friendly";
      if (key === "common.team") return "Team";
      if (key === "common.competition") return "Competition";
      if (key === "common.viewTeam") return "View team";
      if (key === "common.played") return "P";
      if (key === "common.won") return "W";
      if (key === "common.drawn") return "D";
      if (key === "common.lost") return "L";
      if (key === "common.gf") return "GF";
      if (key === "common.ga") return "GA";
      if (key === "common.gd") return "GD";
      if (key === "common.pts") return "Pts";
      if (typeof params === "string") return params;
      if (params && typeof params === "object" && "defaultValue" in params)
        return params.defaultValue as string;
      return key;
    },
    i18n: { language: "en" },
  }),
}));

const mockedInvoke = vi.mocked(invoke);

/** `slice` for the schedule, and nothing else: no league shows last season's final table. */
function answerSchedule(slice: ScheduleSlice) {
  mockedInvoke.mockImplementation(async (command) => (command === "get_schedule" ? slice : null));
}

// ─── Helpers ────────────────────────────────────────────────────────────────

function makeFixture(overrides: Partial<FixtureData> = {}): FixtureData {
  return {
    competitive: true,
    advancing_team_id: null,
    id: "fixture-1",
    matchday: 1,
    date: "2026-08-01",
    home_team_id: "team-1",
    away_team_id: "team-2",
    competition: "League",
    status: "Completed",
    result: { home_goals: 2, away_goals: 1, home_scorers: [], away_scorers: [] },
    ...overrides,
  };
}

function makeGroup(overrides: Partial<MatchdayGroup> = {}): MatchdayGroup {
  return {
    key: "league-1-league-1",
    date: "2026-09-05",
    matchday: 1,
    competition: "League",
    is_next_user_match: false,
    fixtures: [
      {
        id: "fix-1",
        matchday: 1,
        date: "2026-09-05",
        home_team_id: "team-1",
        home_team_name: "Alpha FC",
        away_team_id: "team-2",
        away_team_name: "Beta FC",
        competition: "League",
        competition_id: "league-1",
        status: "Scheduled",
        result: null,
      },
    ],
    ...overrides,
  };
}

function makeSlice(overrides: Partial<ScheduleSlice> = {}): ScheduleSlice {
  return {
    competition_id: "league-1",
    competition_name: "Premier League",
    today: "2026-08-15",
    past_groups: [],
    upcoming_groups: [makeGroup({ is_next_user_match: true })],
    next_user_match_date: "2026-09-05",
    ...overrides,
  };
}

function makeGameState(withCompetition: boolean): GameStateData {
  const competition: GameStateData["competitions"] = withCompetition
    ? [
        {
          id: "league-1",
          name: "Premier League",
          season: 1,
          participant_ids: ["team-1", "team-2"],
          fixtures: [makeFixture()],
          standings: [
            {
              team_id: "team-1",
              played: 1,
              won: 1,
              drawn: 0,
              lost: 0,
              goals_for: 2,
              goals_against: 1,
              points: 3,
            },
            {
              team_id: "team-2",
              played: 1,
              won: 0,
              drawn: 0,
              lost: 1,
              goals_for: 1,
              goals_against: 2,
              points: 0,
            },
          ],
        },
      ]
    : [];

  return {
    // The season is under way, so the standings are live.
    season_context: createSeasonContext({ phase: "InSeason", season_start: "2026-08-01" }),
    clock: { current_date: "2026-08-10T00:00:00Z", start_date: "2026-07-01T00:00:00Z" },
    manager: {
      display_name: "Jane Doe",
      id: "manager-1",
      first_name: "Jane",
      last_name: "Doe",
      date_of_birth: "1980-01-01",
      nationality: "GB",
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
    teams: [makeTeam(), makeTeam({ id: "team-2", name: "Beta FC", short_name: "BET" })],
    players: [],
    staff: [],
    messages: [],
    news: [],
    league: withCompetition
      ? {
          id: "league-1",
          name: "Premier League",
          season: 1,
          fixtures: [makeFixture()],
          standings: [],
        }
      : null,
    competitions: competition,
    active_competition_ids: withCompetition ? ["league-1"] : [],
    scouting_assignments: [],
    board_objectives: [],
  };
}

// ─── Tests ──────────────────────────────────────────────────────────────────

describe("ScheduleTab", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    Element.prototype.scrollIntoView = vi.fn();
    answerSchedule(makeSlice());
  });

  it("renders the empty state when there are no competitions", () => {
    render(<ScheduleTab gameState={makeGameState(false)} onSelectTeam={vi.fn()} />);
    expect(screen.getByText("No league")).toBeInTheDocument();
    // No invoke call if there are no competitions.
    expect(mockedInvoke).not.toHaveBeenCalled();
  });

  it("fetches the schedule slice on mount and shows upcoming fixture", async () => {
    render(<ScheduleTab gameState={makeGameState(true)} onSelectTeam={vi.fn()} />);
    await waitFor(() => {
      expect(screen.getByTestId("schedule-fixture-fix-1")).toBeInTheDocument();
    });
    expect(mockedInvoke).toHaveBeenCalledWith("get_schedule", {
      query: { competition_id: "league-1" },
    });
  });

  it("names the date a moved fixture was first scheduled for, and only on moved fixtures", async () => {
    const moved = { ...makeGroup().fixtures[0], id: "moved", rescheduled_from: "2026-09-02" };
    const unmoved = { ...makeGroup().fixtures[0], id: "unmoved", rescheduled_from: null };
    answerSchedule(makeSlice({ upcoming_groups: [makeGroup({ fixtures: [moved, unmoved] })] }));
    render(<ScheduleTab gameState={makeGameState(true)} onSelectTeam={vi.fn()} />);
    await waitFor(() => {
      expect(screen.getByTestId("schedule-fixture-moved")).toBeInTheDocument();
    });
    expect(screen.getByTestId("moved-from-moved")).toHaveTextContent(
      `Moved from ${formatMatchDate("2026-09-02")}`,
    );
    expect(screen.queryByTestId("moved-from-unmoved")).not.toBeInTheDocument();
  });

  it("marks the next user match group with a badge", async () => {
    render(<ScheduleTab gameState={makeGameState(true)} onSelectTeam={vi.fn()} />);
    await waitFor(() => {
      expect(screen.getByText("Next match")).toBeInTheDocument();
    });
  });

  it("labels a friendly group as 'Friendly' instead of the league name", async () => {
    const slice = makeSlice({
      upcoming_groups: [
        makeGroup({
          key: "g-friendly",
          competition: "Friendly",
          matchday: 0,
          fixtures: [
            {
              id: "fix-friendly",
              matchday: 0,
              date: "2026-09-05",
              home_team_id: "team-1",
              home_team_name: "Alpha FC",
              away_team_id: "team-2",
              away_team_name: "Beta FC",
              competition: "Friendly",
              competition_id: "friendly-1",
              status: "Scheduled",
              result: null,
            },
          ],
        }),
      ],
    });
    answerSchedule(slice);

    render(<ScheduleTab gameState={makeGameState(true)} onSelectTeam={vi.fn()} />);

    await waitFor(() => {
      expect(screen.getByText(`Friendly – ${formatMatchDate("2026-09-05")}`)).toBeInTheDocument();
    });
    expect(screen.queryByText(/Premier League/)).not.toBeInTheDocument();
  });

  it("uses the translated competition name for a cup group header", async () => {
    const state = makeGameState(true);
    const competition = state.competitions?.[0];
    if (!competition) throw new Error("expected a competition");
    competition.name = "2026 World Cup";
    competition.name_key = "tournaments.competitions.worldCup";
    competition.season = 2026;
    answerSchedule(
      makeSlice({
        competition_name: "2026 World Cup",
        upcoming_groups: [makeGroup({ competition: "InternationalNation" })],
      }),
    );

    render(<ScheduleTab gameState={state} onSelectTeam={vi.fn()} />);

    await waitFor(() => {
      expect(
        screen.getByText(`Copa do Mundo 2026 – ${formatMatchDate("2026-09-05")}`),
      ).toBeInTheDocument();
    });
  });

  it("fixtures view shows all fixture rows from the slice", async () => {
    const slice = makeSlice({
      upcoming_groups: [
        makeGroup({
          key: "g1",
          fixtures: [
            {
              id: "fix-upcoming",
              matchday: 1,
              date: "2026-09-05",
              home_team_id: "team-1",
              home_team_name: "Alpha FC",
              away_team_id: "team-2",
              away_team_name: "Beta FC",
              competition: "League",
              competition_id: "league-1",
              status: "Scheduled",
              result: null,
            },
          ],
        }),
      ],
      past_groups: [
        makeGroup({
          key: "g0",
          date: "2026-08-01",
          fixtures: [
            {
              id: "fix-past",
              matchday: 0,
              date: "2026-08-01",
              home_team_id: "team-2",
              home_team_name: "Beta FC",
              away_team_id: "team-1",
              away_team_name: "Alpha FC",
              competition: "League",
              competition_id: "league-1",
              status: "Completed",
              result: { home_goals: 1, away_goals: 2 },
            },
          ],
        }),
      ],
    });
    answerSchedule(slice);

    render(<ScheduleTab gameState={makeGameState(true)} onSelectTeam={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: /Fixtures/i }));

    await waitFor(() => {
      expect(screen.getByTestId("schedule-fixture-fix-upcoming")).toBeInTheDocument();
      expect(screen.getByTestId("schedule-fixture-fix-past")).toBeInTheDocument();
    });
  });

  it("calendar view offers context menu actions for fixture teams", async () => {
    const onSelectTeam = vi.fn();
    render(<ScheduleTab gameState={makeGameState(true)} onSelectTeam={onSelectTeam} />);

    await waitFor(() => {
      expect(screen.getByTestId("schedule-fixture-fix-1")).toBeInTheDocument();
    });

    fireEvent.contextMenu(screen.getByTestId("schedule-fixture-fix-1"));
    fireEvent.click(screen.getByRole("menuitem", { name: /View team: Beta FC/i }));
    expect(onSelectTeam).toHaveBeenCalledWith("team-2");
  });

  it("switches to standings and lets the user click a team", async () => {
    const onSelectTeam = vi.fn();
    render(<ScheduleTab gameState={makeGameState(true)} onSelectTeam={onSelectTeam} />);

    fireEvent.click(screen.getByRole("button", { name: /Standings/i }));
    await waitFor(() => {
      expect(screen.getByTestId("schedule-standings-row-team-2")).toBeInTheDocument();
    });
    fireEvent.click(screen.getByText("Beta FC"));
    expect(onSelectTeam).toHaveBeenCalledWith("team-2");
  });

  /** Given the schedule, when standings open, then the first column announces a league place. */
  it("names the schedule rank column with the table position label", async () => {
    render(<ScheduleTab gameState={makeGameState(true)} onSelectTeam={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: "Standings" }));

    expect(
      await screen.findByRole("columnheader", { name: "endOfSeason.position" }),
    ).toBeInTheDocument();
  });

  /** Given the active competition, when standings open, then the rows follow league order. */
  it.each(tableOrderCases())("uses $rule in the schedule", async ({ standings, order }) => {
    const game = makeGameState(true);
    const league = game.competitions?.[0];
    assert(league);
    league.standings = standings;
    render(<ScheduleTab gameState={game} onSelectTeam={vi.fn()} />);

    fireEvent.click(screen.getByRole("button", { name: "Standings" }));

    const clubs = await screen.findAllByRole("cell", { name: /^(Alpha|Beta) FC$/ });
    expect(clubs.map((cell) => cell.textContent)).toEqual(order);
  });

  /** Given a mid-table berth, when standings open, then only the supplied places are marked. */
  it("draws the supplied places in the schedule table", async () => {
    const state = makeGameState(true);
    const standing = (teamId: string, points: number) => ({
      team_id: teamId,
      played: 3,
      won: points / 3,
      drawn: 0,
      lost: 3 - points / 3,
      goals_for: points,
      goals_against: 3,
      points,
    });
    state.competitions = [
      {
        id: "eng-1",
        name: "First Division",
        zones: { promotion: [2], relegation: [3, 4] },
        season: 1,
        country_id: "ENG",
        priority: 0,
        participant_ids: ["team-1", "team-2", "team-3", "team-4"],
        fixtures: [],
        standings: [
          standing("team-1", 9),
          standing("team-2", 6),
          standing("team-3", 3),
          standing("team-4", 0),
        ],
      },
      {
        id: "eng-2",
        name: "Second Division",
        season: 1,
        country_id: "ENG",
        priority: 1,
        participant_ids: ["team-5", "team-6", "team-7", "team-8"],
        fixtures: [],
        standings: [],
      },
    ];
    state.active_competition_ids = ["eng-1", "eng-2"];

    render(<ScheduleTab gameState={state} onSelectTeam={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: /Standings/i }));

    expect(await screen.findByRole("cell", { name: "4 Relegation" })).toBeInTheDocument();
    expect(screen.getByRole("cell", { name: "3 Relegation" })).toBeInTheDocument();
    expect(screen.getByRole("cell", { name: "2 Promotion" })).toBeInTheDocument();
    expect(screen.queryByRole("cell", { name: /^1 / })).not.toBeInTheDocument();
    expect(screen.getByText("Relegation")).toBeInTheDocument();
  });

  /** Given a completed fixture, when the calendar shows it, then the club stays at full opacity. */
  it("sets past results apart without fading the club name", async () => {
    const past = makeGroup({ key: "past", date: "2026-08-01" });
    past.fixtures = past.fixtures.map((fixture) => ({
      ...fixture,
      id: "completed",
      date: past.date,
      status: "Completed",
      result: { home_goals: 1, away_goals: 0 },
    }));
    answerSchedule(makeSlice({ past_groups: [past] }));
    render(<ScheduleTab gameState={makeGameState(true)} onSelectTeam={vi.fn()} />);

    const result = await screen.findByTestId("schedule-fixture-completed");
    const club = within(result).getByText("Alpha FC");
    expect(club.closest('[class*="opacity-"]')).toBeNull();
    expect(club.closest(".bg-sunken")).not.toBeNull();
    expect(screen.getByTestId("schedule-fixture-fix-1").closest(".bg-sunken")).toBeNull();
  });

  it("calendar shows past groups with load-more when there are many", async () => {
    const pastGroups: MatchdayGroup[] = Array.from({ length: 7 }, (_, i) => ({
      key: `past-${i}`,
      date: `2026-08-${String(i + 1).padStart(2, "0")}`,
      matchday: i + 1,
      competition: "League",
      is_next_user_match: false,
      fixtures: [
        {
          id: `fix-past-${i}`,
          matchday: i + 1,
          date: `2026-08-${String(i + 1).padStart(2, "0")}`,
          home_team_id: "team-1",
          home_team_name: "Alpha FC",
          away_team_id: "team-2",
          away_team_name: "Beta FC",
          competition: "League",
          competition_id: "league-1",
          status: "Completed",
          result: { home_goals: 1, away_goals: 0 },
        },
      ],
    }));
    answerSchedule(makeSlice({ upcoming_groups: [], past_groups: pastGroups }));

    render(<ScheduleTab gameState={makeGameState(true)} onSelectTeam={vi.fn()} />);

    // First page of past groups (4) visible, more not visible yet.
    await waitFor(() => {
      expect(screen.getByTestId("schedule-fixture-fix-past-0")).toBeInTheDocument();
    });
    expect(screen.getByTestId("schedule-fixture-fix-past-3")).toBeInTheDocument();
    expect(screen.queryByTestId("schedule-fixture-fix-past-4")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /Load more/i }));
    expect(screen.getByTestId("schedule-fixture-fix-past-4")).toBeInTheDocument();
    expect(screen.getByTestId("schedule-fixture-fix-past-6")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Load more/i })).not.toBeInTheDocument();
  });

  /**
   * Given a cup with a table before the league the game selected for the club
   * When Schedule opens
   * Then it requests the league fixtures first.
   */
  it("opens the club's league ahead of a cup with standings", async () => {
    const state = makeGameState(true);
    const league = state.competitions?.[0];
    assert(league);
    league.kind = "League";
    league.scope = "Domestic";
    const cup = { ...league, id: "cup", name: "City Cup", kind: "Cup", fixtures: [] };
    state.competitions = [cup, league];
    state.active_competition_ids = ["cup", league.id];

    render(<ScheduleTab gameState={state} onSelectTeam={vi.fn()} />);

    // The first request: a cup asked for first and replaced later would still flash on screen.
    await waitFor(() => {
      expect(mockedInvoke.mock.calls.find(([command]) => command === "get_schedule")).toEqual([
        "get_schedule",
        { query: { competition_id: league.id } },
      ]);
    });
    expect(screen.getByRole("combobox", { name: "Competition" })).toHaveTextContent(
      "Premier League",
    );
  });

  /**
   * Given the season starts with an empty cup and league table
   * When Schedule opens before either has rows
   * Then it requests the league selected by the game.
   */
  it("opens the league even before the tables have rows", async () => {
    const state = makeGameState(true);
    const league = state.competitions?.[0];
    assert(league);
    league.kind = "League";
    league.standings = [];
    const cup = { ...league, id: "cup", name: "City Cup", kind: "Cup", fixtures: [] };
    state.competitions = [cup, league];
    state.active_competition_ids = ["cup", league.id];

    render(<ScheduleTab gameState={state} onSelectTeam={vi.fn()} />);

    await waitFor(() => {
      expect(mockedInvoke.mock.calls.find(([command]) => command === "get_schedule")).toEqual([
        "get_schedule",
        { query: { competition_id: league.id } },
      ]);
    });
  });

  it("competition switcher triggers a new fetch", async () => {
    const state = makeGameState(true);
    state.competitions = [
      {
        id: "eng-1",
        name: "England First Division",
        season: 1,
        participant_ids: ["team-1", "team-2"],
        fixtures: [],
        standings: [],
      },
      {
        id: "bra-1",
        name: "Brazil First Division",
        season: 1,
        participant_ids: ["team-3", "team-4"],
        fixtures: [],
        standings: [],
      },
    ];
    state.active_competition_ids = ["eng-1", "bra-1"];

    render(<ScheduleTab gameState={state} onSelectTeam={vi.fn()} />);

    await waitFor(() => {
      expect(mockedInvoke).toHaveBeenCalledWith("get_schedule", {
        query: { competition_id: "eng-1" },
      });
    });

    await act(async () => {
      fireEvent.click(screen.getByRole("combobox"));
    });
    await act(async () => {
      fireEvent.click(screen.getByRole("option", { name: "Brazil First Division" }));
    });

    await waitFor(() => {
      expect(mockedInvoke).toHaveBeenCalledWith("get_schedule", {
        query: { competition_id: "bra-1" },
      });
    });
  });

  /**
   * Given a career that follows only a Brazilian league, and a club in the English one
   * When the schedule opens
   * Then it opens on the club's own league, and offers the followed one beside it.
   */
  it("opens on the club's league though the career does not follow it", async () => {
    const state = makeGameState(true);
    state.competitions = [
      {
        id: "bra-1",
        name: "Brazil First Division",
        season: 1,
        participant_ids: ["team-3", "team-4"],
        fixtures: [],
        standings: [],
      },
      {
        id: "eng-1",
        name: "England First Division",
        season: 1,
        participant_ids: ["team-1", "team-2"],
        fixtures: [],
        standings: [],
      },
    ];
    state.active_competition_ids = ["bra-1"];

    render(<ScheduleTab gameState={state} onSelectTeam={vi.fn()} />);

    await waitFor(() => {
      expect(mockedInvoke).toHaveBeenCalledWith("get_schedule", {
        query: { competition_id: "eng-1" },
      });
    });
    fireEvent.click(screen.getByRole("combobox", { name: "Competition" }));
    expect(screen.getByRole("option", { name: "Brazil First Division" })).toBeInTheDocument();
  });

  /**
   * Given opening and closing competitions at the same tier
   * When the schedule selector renders
   * Then both localized option labels include their phase
   */
  it("keeps split-season phases visible in the schedule selector", async () => {
    const state = makeGameState(true);
    const calendar = (phase: "opening" | "closing") => ({
      definition_id: `ar-d3-${phase}`,
      edition_basis: { kind: "calendarYear" as const },
      league_legs: 2,
      matchday_gap_days: null,
      season: { division: { familyId: "ar-league", tier: 3, phase } },
    });
    state.competitions = [
      {
        id: "ar-d3-apertura",
        name: "Argentina Division 3 Apertura",
        name_key: "tournaments.competitions.tierDivision",
        country_id: "AR",
        season: 2032,
        calendar: calendar("opening"),
        participant_ids: ["team-1", "team-2"],
        fixtures: [],
        standings: [],
      },
      {
        id: "ar-d3-clausura",
        name: "Argentina Division 3 Clausura",
        name_key: "tournaments.competitions.tierDivision",
        country_id: "AR",
        season: 2032,
        calendar: calendar("closing"),
        participant_ids: ["team-1", "team-2"],
        fixtures: [],
        standings: [],
      },
    ];
    state.active_competition_ids = ["ar-d3-apertura", "ar-d3-clausura"];

    render(<ScheduleTab gameState={state} onSelectTeam={vi.fn()} />);

    await waitFor(() => {
      expect(screen.getByRole("combobox", { name: "Competition" })).toHaveTextContent(
        "Argentina Division 3 Opening tournament",
      );
    });
    fireEvent.click(screen.getByRole("combobox", { name: "Competition" }));

    expect(
      screen.getByRole("option", { name: "Argentina Division 3 Opening tournament" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("option", { name: "Argentina Division 3 Closing tournament" }),
    ).toBeInTheDocument();
  });

  it("hides the international toggle when there are no national-team fixtures", () => {
    render(<ScheduleTab gameState={makeGameState(true)} onSelectTeam={vi.fn()} />);
    expect(screen.queryByRole("button", { name: /International/i })).not.toBeInTheDocument();
  });

  it("scrolls to the group card when a calendar day with fixtures is clicked", async () => {
    render(<ScheduleTab gameState={makeGameState(true)} onSelectTeam={vi.fn()} />);

    // Wait for the slice to load so the group card div is in the DOM and its ref registered.
    await waitFor(() => {
      expect(screen.getByTestId("schedule-fixture-fix-1")).toBeInTheDocument();
    });

    // The calendar opens on 2026-09 (focusDate = next_user_match_date = "2026-09-05").
    // The group card registers its ref at group.date = "2026-09-05".
    fireEvent.click(screen.getByTestId("calendar-day-2026-09-05"));

    expect(Element.prototype.scrollIntoView).toHaveBeenCalledWith({
      behavior: "smooth",
      block: "start",
    });
  });

  it("auto-scrolls to next user fixture on load when mid-season past groups exist", async () => {
    const slice = makeSlice({
      past_groups: [
        makeGroup({
          key: "g-past",
          date: "2026-08-01",
          matchday: 0,
          fixtures: [
            {
              id: "fix-past",
              matchday: 0,
              date: "2026-08-01",
              home_team_id: "team-2",
              home_team_name: "Beta FC",
              away_team_id: "team-1",
              away_team_name: "Alpha FC",
              competition: "League",
              competition_id: "league-1",
              status: "Completed",
              result: { home_goals: 1, away_goals: 2 },
            },
          ],
        }),
      ],
      upcoming_groups: [makeGroup({ is_next_user_match: true })],
      next_user_match_date: "2026-09-05",
    });
    answerSchedule(slice);

    render(<ScheduleTab gameState={makeGameState(true)} onSelectTeam={vi.fn()} />);

    // Wait for upcoming fixture group to be in the DOM so its ref is registered.
    await waitFor(() => {
      expect(screen.getByTestId("schedule-fixture-fix-1")).toBeInTheDocument();
    });

    // The auto-scroll fires after a 50ms timeout; waitFor retries until scrollIntoView is called.
    await waitFor(() => {
      expect(Element.prototype.scrollIntoView).toHaveBeenCalledWith({
        behavior: "smooth",
        block: "start",
      });
    });
  });

  it("shows national-team fixtures and call-ups in the international view", async () => {
    const state = makeGameState(true);
    state.players = [
      { id: "p1", match_name: "Called Up", team_id: "team-1" } as GameStateData["players"][number],
    ];
    state.national_teams = [
      {
        id: "nt-eng",
        name: "England",
        football_nation: "EN",
        squad_player_ids: ["p1"],
        reputation: 80,
        fixtures: [
          makeFixture({
            id: "int-fix-1",
            competition: "InternationalNation",
            home_team_id: "nt-eng",
            away_team_id: "nt-esp",
            status: "Scheduled",
            result: null,
          }),
        ],
      },
    ] as GameStateData["national_teams"];

    render(<ScheduleTab gameState={state} onSelectTeam={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: /International/i }));

    expect(screen.getByTestId("schedule-callup-p1")).toBeInTheDocument();
    expect(screen.getByTestId("schedule-international-int-fix-1")).toBeInTheDocument();
  });

  function completedGroup(competitionId: string) {
    return makeGroup({
      key: "played",
      date: "2026-08-02",
      fixtures: [
        {
          ...makeGroup().fixtures[0],
          date: "2026-08-02",
          competition_id: competitionId,
          status: "Completed",
          result: { home_goals: 1, away_goals: 0 },
        },
      ],
    });
  }

  /** Given a finished match outside the career's leagues, when its score opens in Fixtures,
   * then the report comes from that competition and supplies the scorers missing from the row. */
  it("opens an unfollowed league's report from the schedule fixture list", async () => {
    const game = makeGameState(true);
    game.career_token = 57;
    game.players = [createPlayer({ team_id: "east", match_name: "R. Reis" })];
    const other = makeFixture({
      id: "fix-1",
      home_team_id: "east",
      away_team_id: "west",
      result: {
        home_goals: 1,
        away_goals: 0,
        home_scorers: [{ player_id: "player-1", minute: 14 }],
        away_scorers: [],
      },
    });
    game.competitions?.push({
      id: "coast",
      name: "Coastal League",
      season: 1,
      fixtures: [other],
      standings: [],
    });
    const group = completedGroup("coast");
    group.fixtures[0] = {
      ...group.fixtures[0],
      home_team_id: "east",
      home_team_name: "East FC",
      away_team_id: "west",
      away_team_name: "West FC",
    };
    const own = makeSlice();
    const abroad = makeSlice({
      competition_id: "coast",
      competition_name: "Coastal League",
      upcoming_groups: [],
      past_groups: [group],
      next_user_match_date: null,
    });
    mockedInvoke.mockImplementation(async (command, args) => {
      if (command === "get_match_report") return matchReport();
      if (command === "get_final_table") return null;
      return (args as { query: { competition_id: string } }).query.competition_id === "coast"
        ? abroad
        : own;
    });
    const select = vi.fn();
    render(<ScheduleTab gameState={game} onSelectTeam={select} />);
    fireEvent.click(screen.getByRole("button", { name: "Fixtures" }));
    fireEvent.click(screen.getByRole("combobox", { name: "Competition" }));
    fireEvent.click(screen.getByRole("option", { name: "Coastal League" }));
    const score = await screen.findByRole("button", { name: /East FC 1 - 0 West FC/ });
    fireEvent.click(screen.getByRole("button", { name: "East FC" }));
    expect(select).toHaveBeenCalledWith("east");
    const reads = () => mockedInvoke.mock.calls.filter(([cmd]) => cmd === "get_match_report");
    expect(reads()).toHaveLength(0);

    fireEvent.click(score);

    expect(await screen.findByRole("heading", { name: "match.scorers" })).toBeInTheDocument();
    const dialog = screen.getByRole("dialog", { name: "match.matchDetails" });
    expect(dialog).toHaveTextContent("R. Reis 14'");
    expect(reads()).toEqual([
      ["get_match_report", { careerToken: 57, competitionId: "coast", fixtureId: "fix-1" }],
    ]);
    fireEvent.keyDown(dialog, { key: "Escape" });
    expect(score).toHaveFocus();
  });

  /**
   * Given the manager's preseason, with last season's final table kept
   * When Standings is opened
   * Then it shows that table, marked as last season's, in place of the note that it opens later
   */
  it("shows last season's final table in Standings until the new season starts", async () => {
    const game = makeGameState(true);
    game.season_context = createSeasonContext({ season_start: "2026-09-05" });
    const league = game.competitions?.[0];
    assert(league);
    const answers: Record<string, unknown> = {
      get_schedule: makeSlice(),
      get_final_table: {
        competition: { ...league, season: 2025 },
        zones: { promotion: [], relegation: [2] },
        new_season_starts_on: "2026-09-05",
        player_names: {},
      },
    };
    mockedInvoke.mockImplementation(async (command) => answers[command] ?? null);
    render(<ScheduleTab gameState={game} onSelectTeam={vi.fn()} />);

    fireEvent.click(screen.getByRole("button", { name: "Standings" }));

    expect(await screen.findByRole("note")).toHaveTextContent("season.lastSeasonsFinalTable");
    expect(screen.getByRole("heading", { name: /Season 2025/ })).toBeInTheDocument();
    expect(screen.getByRole("cell", { name: "2 Relegation" })).toBeInTheDocument();
    expect(screen.queryByText("season.standingsLocked")).toBeNull();
  });

  /** Given a scorer who has retired and left the game's players, when his match's report opens,
   * then the report names him. */
  it("names a retired scorer in the opened report", async () => {
    const game = makeGameState(true);
    const slice = makeSlice({ upcoming_groups: [], past_groups: [completedGroup("league-1")] });
    const report = matchReport("gone", { gone: retiredName("C. Alves") });
    const answers: Record<string, unknown> = { get_schedule: slice, get_match_report: report };
    mockedInvoke.mockImplementation(async (command) => answers[command] ?? null);
    render(<ScheduleTab gameState={game} onSelectTeam={vi.fn()} />);

    fireEvent.click(await screen.findByRole("button", { name: /Alpha FC 1 - 0 Beta FC/ }));

    expect(await screen.findByRole("heading", { name: "match.scorers" })).toBeInTheDocument();
    expect(screen.getByRole("dialog")).toHaveTextContent("C. Alves 14'");
  });

  /** Given a past result in Calendar, when details open from its menu, then the score owns focus on close. */
  it("opens the calendar result from its menu and returns to the score", async () => {
    const slice = makeSlice({
      upcoming_groups: [],
      past_groups: [completedGroup("league-1")],
      next_user_match_date: null,
    });
    mockedInvoke.mockImplementation(async (command) => (command === "get_schedule" ? slice : null));
    render(<ScheduleTab gameState={makeGameState(true)} onSelectTeam={vi.fn()} />);
    const score = await screen.findByRole("button", { name: /Alpha FC 1 - 0 Beta FC/ });
    fireEvent.contextMenu(score);
    fireEvent.click(screen.getByRole("menuitem", { name: "match.matchDetails" }));
    expect(await screen.findByRole("dialog", { name: "match.matchDetails" })).toHaveTextContent(
      "Alpha FC 1 – 0 Beta FC",
    );
    fireEvent.click(screen.getByRole("button", { name: "common.close" }));
    expect(score).toHaveFocus();
  });

  /** Given a played score, when the same league loads in another career, then old rows go away. */
  it("hides the previous career's scores while the new schedule loads", async () => {
    answerSchedule(makeSlice({ upcoming_groups: [], past_groups: [completedGroup("league-1")] }));
    const score = { name: /Alpha FC 1 - 0 Beta FC/ };
    const page = render(
      <ScheduleTab
        gameState={{ ...makeGameState(true), career_token: 7 }}
        onSelectTeam={vi.fn()}
      />,
    );
    expect(await screen.findByRole("button", score)).toBeInTheDocument();
    mockedInvoke.mockReturnValue(new Promise(() => {}));
    page.rerender(
      <ScheduleTab
        gameState={{ ...makeGameState(true), career_token: 8 }}
        onSelectTeam={vi.fn()}
      />,
    );
    expect(screen.queryByRole("button", score)).toBeNull();
  });

  /** Given the fixture list stays open, when matchday passes, then vs becomes a report button. */
  it("offers the new result when the day advances on the schedule", async () => {
    const game = makeGameState(true);
    const group = completedGroup("league-1");
    group.date = "2026-08-10";
    group.fixtures[0].date = group.date;
    const upcoming = { ...group.fixtures[0], status: "Scheduled", result: null };
    answerSchedule(
      makeSlice({ today: group.date, upcoming_groups: [{ ...group, fixtures: [upcoming] }] }),
    );
    const page = render(<ScheduleTab gameState={game} onSelectTeam={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: "Fixtures" }));
    expect(await screen.findByText("common.vs")).toBeInTheDocument();
    answerSchedule(makeSlice({ upcoming_groups: [], past_groups: [group] }));

    const clock = { ...game.clock, current_date: "2026-08-11T00:00:00Z" };
    page.rerender(<ScheduleTab gameState={{ ...game, clock }} onSelectTeam={vi.fn()} />);

    expect(
      await screen.findByRole("button", { name: /Alpha FC 1 - 0 Beta FC/ }),
    ).toBeInTheDocument();
    expect(mockedInvoke.mock.calls.some(([cmd]) => cmd === "get_match_report")).toBe(false);
  });
});
