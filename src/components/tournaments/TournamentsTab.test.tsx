import { act, fireEvent, render, screen } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { assert, beforeEach, describe, expect, it, vi } from "vitest";

import en from "../../i18n/locales/en.json";
import type { NamedMatchReport } from "../../services/scheduleService";
import type { FixtureData, GameStateData } from "../../store/gameStore";
import TournamentsTab from "./TournamentsTab";
import { createPlayer, createSeasonContext, createTeam } from "../../test-utils/factories";
import { matchReport, retiredName } from "../../test-utils/matchReport";
import { tableOrderCases } from "../../test-utils/tableOrder";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, params?: Record<string, string | number>) => {
      if (key === "match.cupPenalties") return `(${params?.home}–${params?.away} on penalties)`;
      if (key === "match.assist") return `assist: ${params?.name}`;
      if (key === "tournaments.noActive") return "No active tournament";
      if (key === "schedule.standings") return "Standings";
      if (key === "schedule.fixtures") return "Fixtures";
      if (key === "common.viewTeam") return "View team";
      if (key === "squad.viewProfile") return "View profile";
      if (key === "tournaments.overview") return "Overview";
      if (key === "tournaments.awardsTab") return "Awards";
      if (key === "tournaments.leagueTable") return "League Table";
      if (key === "tournaments.awards.managerOfSeasonTitle") return "Manager of the Season";
      if (key === "tournaments.awards.managerOfSeasonSubtitle")
        return "Best campaign on the touchline";
      if (key === "tournaments.awards.noDataYet") return "No data yet";
      if (key === "tournaments.awards.units.winRate") return "win rate";
      if (key === "tournaments.nTeams") return `${params?.count} teams`;
      if (key === "tournaments.progress") return "Progress";
      if (key === "tournaments.matches") return "Matches";
      if (key === "tournaments.goals") return "Goals";
      if (key === "tournaments.topScorers") return "Top Scorers";
      if (key === "tournaments.noGoals") return "No goals yet";
      if (key === "schedule.season") return `Season ${params?.number}`;
      if (key === "common.team") return "Team";
      if (key === "common.played") return "P";
      if (key === "common.won") return "W";
      if (key === "common.drawn") return "D";
      if (key === "common.lost") return "L";
      if (key === "common.gd") return "GD";
      if (key === "common.pts") return "Pts";
      if (key === "endOfSeason.position") return "Position";
      if (key === "tournaments.bracket") return "Bracket";
      if (key === "tournaments.group") return `Group ${params?.name}`;
      if (key === "tournaments.bye") return "Bye";
      if (key === "tournaments.roundComplete") return "Complete";
      if (key === "tournaments.roundInProgress") return "In progress";
      if (key === "tournaments.rounds.final") return "Final";
      if (key === "tournaments.rounds.semifinal") return "Semi-finals";
      if (key === "tournaments.rounds.quarterfinal") return "Quarterfinal";
      if (key === "tournaments.rounds.roundOf") return `Round of ${params?.size}`;
      if (key === "schedule.promotionZone") return "Promotion";
      if (key === "schedule.relegationZone") return "Relegation";
      if (key.startsWith("season.phases.")) return key.replace("season.phases.", "");
      if (key === "tournaments.competitions.title") return en.tournaments.competitions.title;
      if (key === "tournaments.competitions.statusNotStarted") return "Not Started";
      if (key === "tournaments.competitions.statusInProgress") return "In Progress";
      if (key === "tournaments.competitions.statusCompleted") return "Completed";
      if (key === "tournaments.competitions.participating") return "Participating";
      if (key === "teamSelect.kinds.League") return "League";
      if (key === "teamSelect.kinds.Cup") return "Cup";
      if (key === "teamSelect.scopes.Domestic") return "Domestic";
      if (key === "teamSelect.scopes.Continental") return "Continental";
      if (key === "teamSelect.scopes.Regional") return "Regional";
      if (key === "teamSelect.scopes.International") return "International";
      return key;
    },
  }),
}));

function createFixture(overrides: Partial<FixtureData> = {}): FixtureData {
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
    result: {
      home_goals: 1,
      away_goals: 0,
      home_scorers: [{ player_id: "player-1", minute: 14 }],
      away_scorers: [],
    },
    ...overrides,
  };
}

function createGameState(withLeague = true): GameStateData {
  return {
    // What the backend sends for a season under way on 10 August: the window is still open.
    season_context: createSeasonContext({
      phase: "InSeason",
      season_start: "2026-08-01",
      season_end: "2027-05-31",
      transfer_window: {
        status: "Open",
        opens_on: "2026-07-02",
        closes_on: "2026-08-31",
        days_until_opens: null,
        days_remaining: 21,
      },
    }),
    clock: {
      current_date: "2026-08-10T00:00:00Z",
      start_date: "2026-07-01T00:00:00Z",
    },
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
    teams: [
      createTeam(),
      createTeam({ id: "team-2", name: "Beta FC", short_name: "BET", manager_id: "manager-2" }),
    ],
    players: [
      createPlayer(),
      createPlayer({ id: "player-2", team_id: "team-2", full_name: "Alex Beta" }),
    ],
    staff: [],
    messages: [],
    news: [],
    league: withLeague
      ? {
          id: "league-1",
          name: "Premier League",
          season: 1,
          fixtures: [createFixture()],
          standings: [
            {
              team_id: "team-1",
              played: 1,
              won: 1,
              drawn: 0,
              lost: 0,
              goals_for: 1,
              goals_against: 0,
              points: 3,
            },
            {
              team_id: "team-2",
              played: 1,
              won: 0,
              drawn: 0,
              lost: 1,
              goals_for: 0,
              goals_against: 1,
              points: 0,
            },
          ],
        }
      : null,
    scouting_assignments: [],
    board_objectives: [],
  };
}

beforeEach(() => {
  vi.mocked(invoke).mockReset();
});

/** The backend's answer to each command named, and null to any other. */
function answerCommands(answers: Record<string, unknown>) {
  vi.mocked(invoke).mockImplementation(async (command) => answers[command] ?? null);
}

describe("TournamentsTab", () => {
  it("renders the empty state when there is no active tournament", () => {
    render(<TournamentsTab gameState={createGameState(false)} onSelectTeam={vi.fn()} />);

    expect(screen.getByText("No active tournament")).toBeInTheDocument();
  });

  it("switches to standings and lets the user select a team", () => {
    const onSelectTeam = vi.fn();

    render(<TournamentsTab gameState={createGameState(true)} onSelectTeam={onSelectTeam} />);

    fireEvent.click(screen.getByRole("button", { name: /Standings/i }));
    fireEvent.click(screen.getAllByText("Beta FC")[0]);

    expect(onSelectTeam).toHaveBeenCalledWith("team-2");
  });

  /** Given a league, when tournament standings open, then the rows are in the order they came. */
  it.each(tableOrderCases())(
    "shows a league table that came with $arrival",
    ({ standings, order }) => {
      const game = createGameState();
      assert(game.league);
      game.league.standings = standings;
      render(<TournamentsTab gameState={game} onSelectTeam={vi.fn()} />);

      fireEvent.click(screen.getByRole("button", { name: "Standings" }));

      const clubs = screen.getAllByRole("button", { name: /^(Alpha|Beta) FC$/ });
      expect(clubs.map((button) => button.textContent)).toEqual(order);
    },
  );

  it("offers fixture context menu actions to open a team", () => {
    const onSelectTeam = vi.fn();

    render(<TournamentsTab gameState={createGameState(true)} onSelectTeam={onSelectTeam} />);

    fireEvent.click(screen.getByRole("button", { name: /Fixtures/i }));
    fireEvent.contextMenu(screen.getByTestId("tournaments-fixture-fixture-1"));
    fireEvent.click(screen.getByRole("menuitem", { name: "View team: Beta FC" }));

    expect(onSelectTeam).toHaveBeenCalledWith("team-2");
  });

  it("offers a top-scorer context menu action to view the player profile", async () => {
    const onSelectPlayer = vi.fn();
    const state = createGameState(true);
    assert(state.league);
    answerCommands({
      get_competitions_view: {
        competitions: [state.league],
        followed_competition_ids: [state.league.id],
        player_names: { "player-1": retiredName("John Smith") },
        top_scorers: { [state.league.id]: [{ player_id: "player-1", goals: 1 }] },
      },
    });

    render(
      <TournamentsTab gameState={state} onSelectPlayer={onSelectPlayer} onSelectTeam={vi.fn()} />,
    );

    fireEvent.contextMenu(await screen.findByTestId("tournaments-top-scorer-player-1"));
    fireEvent.click(screen.getByRole("menuitem", { name: "View profile" }));

    expect(onSelectPlayer).toHaveBeenCalledWith("player-1");
  });

  it("renders a knockout bracket with byes when a cup is selected", () => {
    const state = createGameState(true);
    state.competitions = [
      state.league!,
      {
        id: "cup-1",
        name: "FA Cup",
        season: 1,
        rules: { format: "Knockout", counts_in_season_flow: true },
        participant_ids: ["team-1", "team-2", "team-3"],
        fixtures: [
          createFixture({
            id: "cup-f1",
            competition: "Cup",
            status: "Scheduled",
            result: null,
          }),
        ],
        standings: [],
        knockout_rounds: [
          {
            id: "round-1",
            name: "Semifinal",
            stage: { kind: "semifinal" },
            fixture_ids: ["cup-f1"],
            bye_team_ids: ["team-2"],
            completed: false,
          },
        ],
      },
    ];

    render(<TournamentsTab gameState={state} onSelectTeam={vi.fn()} />);

    fireEvent.click(screen.getByRole("combobox"));
    fireEvent.click(screen.getByRole("option", { name: "FA Cup" }));
    fireEvent.click(screen.getByRole("button", { name: /Bracket/i }));

    expect(screen.getByTestId("tournaments-bracket-cup-f1")).toBeInTheDocument();
    const byes = screen.getByTestId("tournaments-byes-round-1");
    expect(byes).toHaveTextContent("Beta FC");
    expect(screen.getByText("Semi-finals")).toBeInTheDocument();
    // The header reflects entrants, not the (empty) cup standings.
    expect(screen.getByText(/3 teams/)).toBeInTheDocument();
  });

  it("renders group tables for a group-and-knockout competition", () => {
    const state = createGameState(true);
    state.competitions = [
      state.league!,
      {
        id: "cl-1",
        name: "Continental Champions Cup",
        season: 1,
        rules: { format: "GroupAndKnockout", counts_in_season_flow: true },
        participant_ids: ["team-1", "team-2"],
        fixtures: [],
        standings: [],
        groups: [
          {
            id: "cl-1-group-A",
            name: "A",
            team_ids: ["team-1", "team-2"],
            standings: [
              {
                team_id: "team-1",
                played: 1,
                won: 1,
                drawn: 0,
                lost: 0,
                goals_for: 2,
                goals_against: 0,
                points: 3,
              },
              {
                team_id: "team-2",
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
        ],
        knockout_rounds: [],
      },
    ];

    render(<TournamentsTab gameState={state} onSelectTeam={vi.fn()} />);

    fireEvent.click(screen.getByRole("combobox"));
    fireEvent.click(screen.getByRole("option", { name: "Continental Champions Cup" }));

    // The overview shows the group table while the knockout is unseeded.
    expect(screen.getByText("Group A")).toBeInTheDocument();
    expect(screen.getByTestId("tournaments-group-cl-1-group-A")).toBeInTheDocument();

    // The bracket view shows it too.
    fireEvent.click(screen.getByRole("button", { name: /Bracket/i }));
    expect(screen.getAllByTestId("tournaments-group-cl-1-group-A").length).toBeGreaterThan(0);
  });

  it("renders nation names for a World Cup instead of Unknown", () => {
    const state = createGameState(true);
    state.national_teams = [
      {
        id: "nt-bra",
        name: "Brazil",
        football_nation: "BR",
        squad_player_ids: [],
        reputation: 500,
        fixtures: [],
      },
      {
        id: "nt-fra",
        name: "France",
        football_nation: "FR",
        squad_player_ids: [],
        reputation: 500,
        fixtures: [],
      },
    ];
    state.competitions = [
      state.league!,
      {
        id: "wc-2026",
        name: "World Cup 2026",
        season: 2026,
        kind: "InternationalNation",
        rules: { format: "GroupAndKnockout", counts_in_season_flow: true },
        participant_ids: ["nt-bra", "nt-fra"],
        fixtures: [
          createFixture({
            id: "wc-f1",
            home_team_id: "nt-bra",
            away_team_id: "nt-fra",
            competition: "InternationalNation",
            status: "Scheduled",
            result: null,
          }),
        ],
        standings: [],
        groups: [
          {
            id: "wc-group-A",
            name: "A",
            team_ids: ["nt-bra", "nt-fra"],
            standings: [
              {
                team_id: "nt-bra",
                played: 0,
                won: 0,
                drawn: 0,
                lost: 0,
                goals_for: 0,
                goals_against: 0,
                points: 0,
              },
              {
                team_id: "nt-fra",
                played: 0,
                won: 0,
                drawn: 0,
                lost: 0,
                goals_for: 0,
                goals_against: 0,
                points: 0,
              },
            ],
          },
        ],
        knockout_rounds: [],
      },
    ];

    render(<TournamentsTab gameState={state} onSelectTeam={vi.fn()} />);
    fireEvent.click(screen.getByRole("combobox"));
    fireEvent.click(screen.getByRole("option", { name: "World Cup 2026" }));

    expect(screen.getByText("Brazil")).toBeInTheDocument();
    expect(screen.getByText("France")).toBeInTheDocument();
    expect(screen.queryByText("Unknown")).not.toBeInTheDocument();
  });

  it("shows a champion banner when a World Cup winner is recorded", () => {
    const state = createGameState(true);
    state.world_history = {
      world_cup_champions: [{ year: 2026, nation_code: "BR", nation_name: "Brazil" }],
    };
    state.competitions = [
      state.league!,
      {
        id: "wc-2026",
        name: "World Cup 2026",
        season: 2026,
        kind: "InternationalNation",
        rules: { format: "GroupAndKnockout", counts_in_season_flow: true },
        participant_ids: [],
        fixtures: [],
        standings: [],
        groups: [],
        knockout_rounds: [],
      },
    ];

    render(<TournamentsTab gameState={state} onSelectTeam={vi.fn()} />);
    fireEvent.click(screen.getByRole("combobox"));
    fireEvent.click(screen.getByRole("option", { name: "World Cup 2026" }));

    expect(screen.getByText("Brazil")).toBeInTheDocument();
    expect(screen.getByText("tournaments.worldCupChampion:")).toBeInTheDocument();
  });

  it("does not show a champion banner for an in-progress World Cup", () => {
    const state = createGameState(true);
    state.world_history = { world_cup_champions: [] };
    state.competitions = [
      state.league!,
      {
        id: "wc-2026",
        name: "World Cup 2026",
        season: 2026,
        kind: "InternationalNation",
        rules: { format: "GroupAndKnockout", counts_in_season_flow: true },
        participant_ids: [],
        fixtures: [],
        standings: [],
        groups: [],
        knockout_rounds: [],
      },
    ];

    render(<TournamentsTab gameState={state} onSelectTeam={vi.fn()} />);
    fireEvent.click(screen.getByRole("combobox"));
    fireEvent.click(screen.getByRole("option", { name: "World Cup 2026" }));

    expect(screen.queryByText("tournaments.worldCupChampion:")).not.toBeInTheDocument();
  });

  /** Given a mid-table berth, when standings open, then only the payload's rows are marked. */
  it("draws the supplied places in the tournaments table", () => {
    const state = createGameState(true);
    const standing = (teamId: string, points: number) => ({
      team_id: teamId,
      played: 2,
      won: points / 3,
      drawn: 0,
      lost: 2 - points / 3,
      goals_for: points,
      goals_against: 2,
      points,
    });
    state.competitions = [
      {
        id: "eng-1",
        name: "First Division",
        season: 1,
        country_id: "ENG",
        priority: 0,
        zones: { promotion: [2], relegation: [4] },
        participant_ids: ["team-1", "team-2", "team-3", "team-4"],
        fixtures: [],
        standings: [
          standing("team-1", 6),
          standing("team-2", 3),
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

    render(<TournamentsTab gameState={state} onSelectTeam={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: /Standings/i }));

    expect(screen.getByRole("cell", { name: "2 Promotion" })).toBeInTheDocument();
    expect(screen.getByRole("cell", { name: "4 Relegation" })).toBeInTheDocument();
    expect(screen.getByText("Relegation")).toBeInTheDocument();
    expect(screen.queryByRole("cell", { name: /^[13] / })).toBeNull();
  });

  /** Given a neighbour and no marks, when standings open, then the screen invents no swap. */
  it("leaves a table without projected places unmarked", () => {
    const state = createGameState(true);
    const league = state.league;
    assert(league);
    state.competitions = [
      { ...league, country_id: "ENG", priority: 0, participant_ids: ["team-1", "team-2"] },
      {
        ...league,
        id: "lower",
        country_id: "ENG",
        priority: 1,
        participant_ids: ["a", "b"],
        standings: [],
      },
    ];
    render(<TournamentsTab gameState={state} onSelectTeam={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: /Standings/i }));

    expect(screen.getByTestId("tournaments-standing-team-2")).toBeInTheDocument();
    expect(screen.queryByText("Relegation")).toBeNull();
  });

  /** Given a fetched table, when it replaces the first paint, then it brings its own zones. */
  it("reads the places on the competitions slice", async () => {
    const state = createGameState(true);
    const league = state.league;
    assert(league);
    state.competitions = [{ ...league, zones: { promotion: [1], relegation: [] } }];
    answerCommands({
      get_competitions_view: {
        competitions: [{ ...league, zones: { promotion: [], relegation: [2] } }],
        followed_competition_ids: [league.id],
        top_scorers: {},
      },
    });
    render(<TournamentsTab gameState={state} onSelectTeam={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: /Standings/i }));

    expect(await screen.findByRole("cell", { name: "2 Relegation" })).toBeInTheDocument();
    expect(screen.queryByRole("cell", { name: "1 Promotion" })).toBeNull();
  });

  /** Given a league and a cup, when the overview opens, then All Competitions lists both. */
  it("lists the league and cup under All Competitions", () => {
    const state = createGameState(true);
    state.competitions = [
      {
        id: "league-1",
        name: "Premier League",
        season: 1,
        scope: "Domestic",
        kind: "League",
        participant_ids: ["team-1", "team-2"],
        fixtures: [createFixture({ status: "Scheduled" })],
        standings: [],
      },
      {
        id: "cup-1",
        name: "Champions Cup",
        season: 1,
        scope: "Continental",
        kind: "Cup",
        participant_ids: ["team-2"],
        fixtures: [],
        standings: [],
      },
    ];

    render(<TournamentsTab gameState={state} onSelectTeam={vi.fn()} />);

    expect(screen.getByRole("heading", { name: "All Competitions" })).toBeInTheDocument();
    expect(screen.getByTestId("competitions-overview-row-league-1")).toBeInTheDocument();
    expect(screen.getByTestId("competitions-overview-row-cup-1")).toBeInTheDocument();
  });

  /** Given only one league, when the overview opens, then it omits the competition list. */
  it("hides All Competitions for a single league", () => {
    const state = createGameState(true);
    render(<TournamentsTab gameState={state} onSelectTeam={vi.fn()} />);
    expect(screen.queryByRole("heading", { name: "All Competitions" })).not.toBeInTheDocument();
    expect(screen.queryByTestId(/competitions-overview-row-/)).not.toBeInTheDocument();
  });

  it("clicking a competitions overview row updates the selected competition", () => {
    const state = createGameState(true);
    state.competitions = [
      {
        id: "league-1",
        name: "Premier League",
        season: 1,
        scope: "Domestic",
        kind: "League",
        participant_ids: ["team-1", "team-2"],
        fixtures: [],
        standings: [],
      },
      {
        id: "cup-1",
        name: "Champions Cup",
        season: 1,
        scope: "Continental",
        kind: "Cup",
        participant_ids: ["team-2"],
        fixtures: [],
        standings: [],
      },
    ];

    render(<TournamentsTab gameState={state} onSelectTeam={vi.fn()} />);

    fireEvent.click(screen.getByTestId("competitions-overview-row-cup-1"));

    expect(screen.getByRole("combobox")).toHaveTextContent("Champions Cup");
  });

  it("renders manager of the season in the awards view", async () => {
    answerCommands({
      get_season_awards: {
        golden_boot: [],
        assist_king: [],
        player_of_year: [],
        clean_sheet_king: [],
        most_appearances: [],
        young_player: [],
        manager_of_season: [
          {
            manager_id: "manager-1",
            manager_name: "Jane Doe",
            team_id: "team-1",
            team_name: "Alpha FC",
            value: 83,
            win_rate: 66,
          },
        ],
      },
    });

    render(<TournamentsTab gameState={createGameState(true)} onSelectTeam={vi.fn()} />);

    fireEvent.click(screen.getByRole("button", { name: /Awards/i }));

    expect(await screen.findByText("Manager of the Season")).toBeInTheDocument();
    expect(screen.getByText("Jane Doe")).toBeInTheDocument();
  });

  const emptyAwards = {
    golden_boot: [],
    assist_king: [],
    player_of_year: [],
    clean_sheet_king: [],
    most_appearances: [],
    young_player: [],
    manager_of_season: [],
  };
  const contextWith = (seasonComplete: boolean): GameStateData["season_context"] => ({
    phase: "InSeason",
    season_complete: seasonComplete,
    season_start: "2026-08-01",
    season_end: "2027-05-31",
    season_over_by_new_year: false,
    days_until_season_start: null,
    transfer_window: {
      status: "Closed",
      opens_on: null,
      closes_on: null,
      days_until_opens: null,
      days_remaining: null,
    },
  });

  /**
   * Given every matchday of the selected league is played, but the backend says the season is not
   * over (a sibling league in the pyramid is still playing)
   * When the awards view opens
   * Then it is captioned as the current leaders, not as honours.
   */
  it("captions the awards as current leaders while the backend says the season is not over", async () => {
    answerCommands({ get_season_awards: emptyAwards });
    const state = createGameState(true);
    state.season_context = contextWith(false);

    render(<TournamentsTab gameState={state} onSelectTeam={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: /Awards/i }));

    expect(await screen.findByText("tournaments.awards.currentLeaders")).toBeInTheDocument();
  });

  /**
   * Given the backend says the season is over
   * When the awards view opens
   * Then no "current leaders" caption is shown, whatever the matchday count says.
   */
  it("shows the awards as honours once the backend says the season is over", async () => {
    answerCommands({ get_season_awards: emptyAwards });
    const state = createGameState(true);
    state.league!.fixtures = state.league!.fixtures.map((fixture) => ({
      ...fixture,
      status: "Scheduled" as const,
      result: null,
    }));
    state.season_context = contextWith(true);

    render(<TournamentsTab gameState={state} onSelectTeam={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: /Awards/i }));
    await screen.findByText("Manager of the Season");

    expect(screen.queryByText("tournaments.awards.currentLeaders")).not.toBeInTheDocument();
  });
});

const details = { name: "match.matchDetails" };
const score = { name: /Alpha FC 1 - 0 Beta FC/ };

function openFixtures(game = createGameState()) {
  const page = render(<TournamentsTab gameState={game} onSelectTeam={vi.fn()} />);
  fireEvent.click(screen.getByRole("button", { name: "Fixtures" }));
  return page;
}

/** Given two leagues with the same fixture id, when the unfollowed one is chosen,
 * then only its selected match is read, including the scorer and the other club's players. */
it("opens just the chosen result in an unfollowed league", async () => {
  const game = createGameState();
  assert(game.league);
  game.career_token = 73;
  game.followed_competition_ids = [game.league.id];
  game.teams.push(
    createTeam({ id: "east", name: "East Borough" }),
    createTeam({ id: "west", name: "West Town" }),
  );
  game.players.push(
    createPlayer({ id: "nine", team_id: "east", match_name: "A. Luna" }),
    createPlayer({ id: "provider", team_id: "east", match_name: "B. Rosa" }),
  );
  const other = createFixture({
    home_team_id: "east",
    away_team_id: "west",
    result: {
      home_goals: 1,
      away_goals: 0,
      home_scorers: [{ player_id: "nine", minute: 14 }],
      away_scorers: [],
    },
  });
  game.competitions = [
    game.league,
    {
      id: "abroad",
      name: "Coastal League",
      season: 1,
      standings: [],
      participant_ids: ["east", "west"],
      fixtures: [other, { ...other, id: "return", home_team_id: "west", away_team_id: "east" }],
    },
  ];
  vi.mocked(invoke).mockImplementation(async (command) =>
    command === "get_match_report" ? matchReport("nine") : null,
  );
  openFixtures(game);
  fireEvent.click(screen.getByRole("combobox", { name: "common.competition" }));
  fireEvent.click(screen.getByRole("option", { name: "Coastal League" }));
  const button = screen.getByRole("button", { name: /East Borough 1 - 0 West Town/ });
  const reads = () => vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === "get_match_report");
  expect(reads()).toHaveLength(0);

  fireEvent.click(button);

  expect(await screen.findByRole("heading", { name: "match.matchEvents" })).toBeInTheDocument();
  expect(reads()).toEqual([
    ["get_match_report", { careerToken: 73, competitionId: "abroad", fixtureId: "fixture-1" }],
  ]);
  const dialog = screen.getByRole("dialog", details);
  expect(dialog).toHaveTextContent("A. Luna (assist: B. Rosa)");
  expect(dialog).toHaveTextContent("A. Luna 14'");
  fireEvent.keyDown(dialog, { key: "Escape" });
  expect(button).toHaveFocus();
});

/** Given a row menu opened from a club, when details close, then focus goes to the score. */
it("returns focus to the score after opening from the fixture menu", async () => {
  vi.mocked(invoke).mockResolvedValue(null);
  openFixtures();
  const club = screen.getByRole("button", { name: "Beta FC" });
  club.focus();
  fireEvent.contextMenu(club);
  fireEvent.click(screen.getByRole("menuitem", details));
  expect(await screen.findByRole("dialog", details)).toHaveTextContent("Alpha FC 1 – 0 Beta FC");
  fireEvent.click(screen.getByRole("button", { name: "common.close" }));
  expect(screen.getByRole("button", score)).toHaveFocus();
});

/** Given an upcoming match, when the row and its menu open, then neither offers a report. */
it("leaves vs plain and the fixture menu for clubs alone before kick-off", () => {
  const game = createGameState();
  assert(game.league);
  game.league.fixtures = [createFixture({ status: "Scheduled", result: null })];
  openFixtures(game);
  const club = screen.getByRole("button", { name: "Beta FC" });
  expect(screen.queryByRole("button", { name: /common.vs|match.matchDetails/ })).toBeNull();
  expect(screen.getByText("common.vs")).toBeInTheDocument();
  fireEvent.contextMenu(club);
  expect(screen.getByRole("menuitem", { name: "View team: Beta FC" })).toBeInTheDocument();
  expect(screen.queryByRole("menuitem", details)).toBeNull();
});

/** Given a pending report, when another career opens on the same ids, then the old answer is lost. */
it("drops an answer from another career with identical fixture ids", async () => {
  let answer: (value: unknown) => void = () => {
    throw new Error("Report was never requested");
  };
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command !== "get_match_report") return null;
    return new Promise((resolve) => {
      answer = resolve;
    });
  });
  const page = openFixtures({ ...createGameState(), career_token: 11 });
  fireEvent.click(screen.getByRole("button", score));
  expect(screen.getByRole("dialog", details)).toHaveTextContent("common.loading");

  page.rerender(
    <TournamentsTab
      gameState={{ ...createGameState(), career_token: 12 }}
      onSelectTeam={vi.fn()}
    />,
  );
  await act(async () => answer(matchReport()));
  expect(screen.queryByRole("dialog", details)).toBeNull();
  expect(screen.queryByText("62%")).toBeNull();
});

function openBracket() {
  const game = createGameState();
  assert(game.league);
  game.career_token = 29;
  const tie = createFixture({
    competition: "Cup",
    advancing_team_id: "team-2",
    result: {
      home_goals: 1,
      away_goals: 1,
      home_scorers: [],
      away_scorers: [],
      home_penalties: 2,
      away_penalties: 4,
    },
  });
  game.competitions = [
    game.league,
    {
      id: "cup",
      name: "City Cup",
      season: 1,
      standings: [],
      fixtures: [tie],
      knockout_rounds: [
        {
          id: "final",
          name: "Final",
          stage: { kind: "final" },
          fixture_ids: [tie.id],
          completed: true,
        },
      ],
    },
  ];
  vi.mocked(invoke).mockImplementation(async (command) =>
    command === "get_match_report" ? matchReport() : null,
  );
  render(<TournamentsTab gameState={game} onSelectTeam={vi.fn()} />);
  fireEvent.click(screen.getByRole("combobox", { name: "common.competition" }));
  fireEvent.click(screen.getByRole("option", { name: "City Cup" }));
  fireEvent.click(screen.getByRole("button", { name: "Bracket" }));
  return screen.getByRole("button", { name: /Alpha FC 1 - 1 Beta FC \(2–4 on penalties\)/ });
}

/** Given a shootout, when its score opens, then the bracket reads the cup tie and keeps the tally. */
it("opens the cup report from the bracket score", async () => {
  const button = openBracket();
  expect(button).toHaveTextContent("(2)");
  expect(button).toHaveTextContent("(4)");
  expect(vi.mocked(invoke).mock.calls.some(([cmd]) => cmd === "get_match_report")).toBe(false);
  fireEvent.click(button);

  expect(await screen.findByRole("heading", { name: "match.quickStats" })).toBeInTheDocument();
  expect(invoke).toHaveBeenCalledWith("get_match_report", {
    careerToken: 29,
    competitionId: "cup",
    fixtureId: "fixture-1",
  });
  fireEvent.keyDown(screen.getByRole("dialog", details), { key: "Escape" });
  expect(button).toHaveFocus();
});

/** Given a finished tie, when its context menu opens details, then the cup result is shown. */
it("opens the cup report from the bracket menu", async () => {
  fireEvent.contextMenu(openBracket());
  fireEvent.click(screen.getByRole("menuitem", details));
  expect(await screen.findByRole("dialog", details)).toHaveTextContent("Alpha FC 1 – 1 Beta FC");
});

/** Opens the league's finished match when the backend answers `report` for it. */
async function openReport(report: NamedMatchReport) {
  vi.mocked(invoke).mockImplementation(async (cmd) => (cmd === "get_match_report" ? report : null));
  openFixtures();
  fireEvent.click(screen.getByRole("button", score));
  expect(await screen.findByRole("heading", { name: "match.matchEvents" })).toBeInTheDocument();
  return screen.getByRole("dialog", details);
}

/** Given a scorer who has retired, when his match's report opens, then the report names him. */
it("keeps a scorer from the archive in the events", async () => {
  const dialog = await openReport(matchReport("gone", { gone: retiredName("C. Alves") }));

  expect(dialog).toHaveTextContent("C. Alves 14'");
});

/** Given a retired player who only assisted, when the report opens, then the goal names him. */
it("names a retired player who only assisted", async () => {
  const dialog = await openReport(matchReport("player-1", { provider: retiredName("B. Rosa") }));

  expect(dialog).toHaveTextContent("J. Smith (assist: B. Rosa)");
});

/** Given a retired player who was only booked, when the report opens, then the card names him. */
it("names a retired player who was only booked", async () => {
  const answer = matchReport("player-1", { booked: retiredName("D. Pires") });
  answer.report.events.push({
    minute: 70,
    event_type: "YellowCard",
    side: "Away",
    player_id: "booked",
    secondary_player_id: null,
  });

  const dialog = await openReport(answer);

  expect(dialog).toHaveTextContent("D. Pires");
});
