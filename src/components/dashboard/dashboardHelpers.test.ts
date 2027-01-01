import { describe, expect, it } from "vitest";

import type { GameStateData, MessageData, PlayerData, TeamData } from "../../store/gameStore";
import type { TeamFinanceSnapshotData } from "../../services/financeService";
import {
  getDashboardAlerts,
  getDashboardSearchResults,
  clubCompetitionLabel,
  getManagerTeamName,
  getTodayMatchFixture,
  getUnreadMessagesCount,
} from "./dashboardHelpers";
import {
  createSeasonContext,
  createSquadFitness,
  defaultTeamTraining,
} from "../../test-utils/factories";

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
    ...defaultTeamTraining,
    founded_year: 1900,
    colors: {
      primary: "#111111",
      secondary: "#ffffff",
    },
    starting_xi_ids: [],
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
    ...overrides,
  };
}

function createMessage(overrides: Partial<MessageData> = {}): MessageData {
  return {
    id: "message-1",
    subject: "Subject",
    body: "Body",
    sender: "Sender",
    sender_role: "Role",
    date: "2025-01-10",
    read: false,
    category: "System",
    priority: "Normal",
    actions: [],
    context: {
      team_id: null,
      player_id: null,
      fixture_id: null,
      match_result: null,
    },
    ...overrides,
  };
}

function createGameState(overrides: Partial<GameStateData> = {}): GameStateData {
  return {
    season_context: createSeasonContext(),
    clock: {
      current_date: "2025-01-10T00:00:00Z",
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
    teams: [createTeam()],
    players: [],
    staff: [],
    messages: [],
    news: [],
    league: {
      id: "league-1",
      name: "League",
      season: 1,
      fixtures: [],
      standings: [],
    },
    scouting_assignments: [],
    board_objectives: [],
    ...overrides,
  };
}

function translateDashboardAlert(key: string, options?: Record<string, unknown>): string {
  return options ? `${key}:${JSON.stringify(options)}` : key;
}

function financeVerdict(overrides: Partial<TeamFinanceSnapshotData> = {}): TeamFinanceSnapshotData {
  return {
    committedTransferFees: 0,
    availableTransferBudget: 300000,
    annualWageBill: 0,
    weeklyWageSpend: 0,
    weeklyWageBudget: 10000,
    weeklyRecurringIncome: 0,
    weeklySponsorIncome: 0,
    projectedWeeklyNet: 0,
    cashRunwayWeeks: null,
    wageBudgetUsagePercent: 0,
    currentlyInDebt: false,
    currentlyOverBudget: false,
    wageBudgetStatus: "stable",
    runwayStatus: "stable",
    overallStatus: "stable",
    marketingCampaignCooldownDaysRemaining: 0,
    cashFlow: [],
    ...overrides,
  };
}

describe("dashboardHelpers", (): void => {
  it("finds today's scheduled fixture for the manager's team", (): void => {
    const fixture = {
      id: "fixture-1",
      matchday: 12,
      date: "2025-01-10",
      home_team_id: "team-1",
      away_team_id: "team-2",
      competition: "League" as const,
      competitive: true,
      advancing_team_id: null,
      status: "Scheduled" as const,
      result: null,
    };
    const gameState = createGameState({
      league: {
        id: "league-1",
        name: "League",
        season: 1,
        fixtures: [fixture],
        standings: [],
      },
    });

    expect(getTodayMatchFixture(gameState)).toEqual(fixture);
  });

  it("finds today's fixture from competitions when league mirror is absent", (): void => {
    const fixture = {
      id: "fixture-2",
      matchday: 1,
      date: "2025-01-10",
      home_team_id: "team-1",
      away_team_id: "team-2",
      competition: "League" as const,
      status: "Scheduled" as const,
      result: null,
    };
    const gameState = createGameState({
      competitions: [
        {
          id: "comp-1",
          name: "League",
          season: 1,
          participant_ids: ["team-1", "team-2"],
          fixtures: [fixture],
          standings: [],
        },
      ],
      active_competition_ids: ["comp-1"],
      league: null,
    } as unknown as Partial<GameStateData>);

    expect(getTodayMatchFixture(gameState)).toEqual(fixture);
  });

  /**
   * Given a career that follows only a cup the club is not in, and a league match of the club today
   * When today's match is asked for
   * Then it is the league match: following decides the news, not whose match it is.
   */
  it("finds today's fixture in a competition the career does not follow", (): void => {
    const base = createGameState();
    const fixture = {
      id: "unfollowed-match",
      date: "2025-01-10",
      home_team_id: "team-2",
      away_team_id: "team-1",
      status: "Scheduled",
    };
    const gameState = createGameState({
      clock: { ...base.clock, current_date: "2025-01-10T12:00:00Z" },
      competitions: [
        { id: "followed-cup", fixtures: [], standings: [] },
        { id: "league-1", fixtures: [fixture], standings: [] },
      ],
      active_competition_ids: ["followed-cup"],
      league: null,
    } as unknown as Partial<GameStateData>);

    expect(getTodayMatchFixture(gameState)?.id).toBe("unfollowed-match");
  });

  it("returns null when no fixture matches today", (): void => {
    const gameState = createGameState();

    expect(getTodayMatchFixture(gameState)).toBeNull();
  });

  it("returns manager team name and unread count", (): void => {
    const gameState = createGameState({
      messages: [createMessage({ id: "m1", read: false }), createMessage({ id: "m2", read: true })],
    });

    expect(getManagerTeamName(gameState)).toBe("Alpha FC");
    expect(getUnreadMessagesCount(gameState)).toBe(1);
  });

  it("filters dashboard search results for teams and players", (): void => {
    const gameState = createGameState({
      teams: [createTeam(), createTeam({ id: "team-2", name: "Bravo United", short_name: "BRV" })],
      players: [
        createPlayer(),
        createPlayer({
          id: "player-2",
          full_name: "Bruno Silva",
          match_name: "B. Silva",
        }),
      ],
    });

    expect(getDashboardSearchResults(gameState, "b")).toEqual({
      matchedPlayers: [],
      matchedTeams: [],
    });

    const results = getDashboardSearchResults(gameState, "br");

    expect(results.matchedPlayers).toHaveLength(1);
    expect(results.matchedPlayers[0].id).toBe("player-2");
    expect(results.matchedTeams).toHaveLength(1);
    expect(results.matchedTeams[0].id).toBe("team-2");
  });

  it("builds dashboard alerts for critical squad issues", (): void => {
    const roster = [
      createPlayer({ id: "p1", condition: 20, injury: { name: "Hamstring", days_remaining: 5 } }),
      createPlayer({ id: "p2", condition: 21, injury: { name: "Ankle", days_remaining: 3 } }),
      createPlayer({ id: "p3", condition: 22 }),
      createPlayer({ id: "p4", condition: 80 }),
      createPlayer({ id: "p5", condition: 80 }),
      createPlayer({ id: "p6", condition: 80 }),
      createPlayer({ id: "p7", condition: 80 }),
      createPlayer({ id: "p8", condition: 80 }),
      createPlayer({ id: "p9", condition: 80 }),
      createPlayer({ id: "p10", condition: 80 }),
      createPlayer({ id: "p11", condition: 80 }),
    ];
    const team = createTeam({
      starting_xi_ids: ["p1", "p2", "p3", "p4", "p5", "p6", "p7", "p8", "p9", "p10", "p11"],
    });
    const gameState = createGameState({
      teams: [team],
      players: roster,
      messages: [createMessage({ id: "urgent-1", priority: "Urgent", read: false })],
    });

    // The backend counts three players in a critical state (injured ones are not in the squad that
    // can play, so they are not among them).
    const fitness = createSquadFitness({ exhausted_count: 3, critical_count: 3 });
    // The backend's lineup fields the whole roster, the two injured players among them.
    const lineup = lineupOf(roster.map((player) => player.id));
    const alerts = getDashboardAlerts(
      gameState,
      true,
      translateDashboardAlert,
      null,
      fitness,
      lineup,
    );
    const alertIds = alerts.map((alert) => alert.id);

    expect(alertIds).toContain("exhausted");
    expect(alertIds).toContain("injured_xi");
    expect(alertIds).toContain("urgent");
    expect(alertIds).toContain("matchxi");
  });

  /** A 4-4-2's slots, the only positions a lineup can name for one. */
  const FOUR_FOUR_TWO_SLOTS = [
    "Goalkeeper",
    "LeftBack",
    "CenterBack",
    "CenterBack",
    "RightBack",
    "LeftMidfielder",
    "CentralMidfielder",
    "CentralMidfielder",
    "RightMidfielder",
    "Striker",
    "Striker",
  ];

  /** A loaded lineup naming `ids` as the eleven the match fields. */
  const lineupOf = (ids: string[]) => ({
    formation: "4-4-2",
    slot_positions: FOUR_FOUR_TWO_SLOTS,
    eleven: ids.map((player_id) => ({ player_id })),
  });

  /**
   * A saved eleven that still names an injured starter, twelve fit players besides him, and a
   * loaded lineup whose eleven has already put a fit player in his place.
   */
  const replacedInjuredStarter = () => {
    const fit = Array.from({ length: 12 }, (_, n) => createPlayer({ id: `f${n}`, condition: 90 }));
    const hurt = createPlayer({
      id: "hurt",
      condition: 90,
      injury: { name: "Hamstring", days_remaining: 5 },
    });
    const saved = ["hurt", ...fit.slice(0, 10).map((player) => player.id)];
    return {
      gameState: createGameState({
        teams: [createTeam({ starting_xi_ids: saved })],
        players: [hurt, ...fit],
      }),
      lineup: lineupOf(fit.slice(0, 11).map((player) => player.id)),
    };
  };

  /**
   * Given a saved eleven that still names an injured starter, twelve fit players besides him, and a
   *       loaded lineup whose eleven has already put a fit player in his place
   * When the dashboard alerts are built
   * Then the injured-starters warning is still raised (the saved eleven has him), and the
   *      incomplete-eleven warning is not (the side that plays is complete).
   */
  it("keeps the injured-starter warning when the backend's lineup has replaced him", (): void => {
    const { gameState, lineup } = replacedInjuredStarter();

    const alerts = getDashboardAlerts(
      gameState,
      false,
      translateDashboardAlert,
      null,
      null,
      lineup,
    );
    const alertIds = alerts.map((alert) => alert.id);

    expect(alertIds).toContain("injured_xi");
    expect(alertIds).not.toContain("xi");
  });

  /**
   * Given the same replaced injured starter, and a match today
   * When the dashboard alerts are built
   * Then there is no match-eleven warning: the side that plays is complete and fit, whoever the
   *      saved eleven names (counting his injury towards who plays would raise it).
   */
  it("does not warn about today's eleven when the lineup has replaced the injured starter", (): void => {
    const { gameState, lineup } = replacedInjuredStarter();

    const alerts = getDashboardAlerts(gameState, true, translateDashboardAlert, null, null, lineup);
    const alertIds = alerts.map((alert) => alert.id);

    expect(alertIds).toContain("injured_xi");
    expect(alertIds).not.toContain("matchxi");
  });

  /**
   * Given a saved eleven of ten fit players with nobody injured in it, eleven players on the books,
   *       and a loaded lineup that tops its eleven up with the one injured player (too few fit ones)
   * When the dashboard alerts are built
   * Then the incomplete-eleven warning is raised (the side that plays is not fully fit) and the
   *      injured-starters one is not (the saved eleven names nobody injured).
   */
  it("warns that the eleven is incomplete when the side that plays is not fully fit", (): void => {
    const fit = Array.from({ length: 10 }, (_, n) => createPlayer({ id: `f${n}`, condition: 90 }));
    const hurt = createPlayer({
      id: "hurt",
      condition: 90,
      injury: { name: "Hamstring", days_remaining: 5 },
    });
    const gameState = createGameState({
      teams: [createTeam({ starting_xi_ids: fit.map((player) => player.id) })],
      players: [...fit, hurt],
    });
    const lineup = lineupOf([...fit.map((player) => player.id), "hurt"]);

    const alerts = getDashboardAlerts(
      gameState,
      false,
      translateDashboardAlert,
      null,
      null,
      lineup,
    );
    const alertIds = alerts.map((alert) => alert.id);

    expect(alertIds).toContain("xi");
    expect(alertIds).not.toContain("injured_xi");
  });

  /**
   * Given the same ten fit players in the saved eleven and a loaded lineup that tops it up with the
   *       injured eleventh, and a match today
   * When the dashboard alerts are built
   * Then the match-day warning about the starting eleven is raised too.
   */
  it("warns on match day when the side that plays is not fully fit", (): void => {
    const fit = Array.from({ length: 10 }, (_, n) => createPlayer({ id: `f${n}`, condition: 90 }));
    const hurt = createPlayer({
      id: "hurt",
      condition: 90,
      injury: { name: "Hamstring", days_remaining: 5 },
    });
    const gameState = createGameState({
      teams: [createTeam({ starting_xi_ids: fit.map((player) => player.id) })],
      players: [...fit, hurt],
    });
    const lineup = lineupOf([...fit.map((player) => player.id), "hurt"]);

    const alerts = getDashboardAlerts(gameState, true, translateDashboardAlert, null, null, lineup);

    expect(alerts.map((alert) => alert.id)).toContain("matchxi");
  });

  /**
   * Given a squad with exhausted players on the injured list, for which the backend counts five
   *       exhausted (below 40) but only one critical (below 25)
   * When the dashboard alerts are built
   * Then there is no exhaustion alert: it follows the backend's critical count, not the exhausted
   *      count and not every player below 25.
   */
  it("raises the exhaustion alert from the backend's critical count, not from the roster", (): void => {
    const roster = ["p1", "p2", "p3"].map((id) =>
      createPlayer({ id, condition: 20, injury: { name: "Hamstring", days_remaining: 5 } }),
    );
    const gameState = createGameState({
      teams: [createTeam({ starting_xi_ids: [] })],
      players: roster,
    });
    const fitness = createSquadFitness({ exhausted_count: 5, critical_count: 1 });

    const alerts = getDashboardAlerts(gameState, false, translateDashboardAlert, null, fitness);

    expect(alerts.map((alert) => alert.id)).not.toContain("exhausted");
  });

  it("builds dashboard alerts for finance pressure", (): void => {
    const team = createTeam({
      finance: 25000,
      wage_budget: 500000,
    });
    const gameState = createGameState({
      teams: [team],
      players: [createPlayer({ id: "p1", wage: 300000 }), createPlayer({ id: "p2", wage: 300000 })],
    });

    const alerts = getDashboardAlerts(
      gameState,
      false,
      translateDashboardAlert,
      financeVerdict({
        runwayStatus: "critical",
        cashRunwayWeeks: 2,
        wageBudgetStatus: "critical",
        wageBudgetUsagePercent: 120,
      }),
    );
    const alertIds = alerts.map((alert) => alert.id);

    expect(alertIds).toContain("finance_crisis");
    expect(alertIds).toContain("wage_pressure");
  });

  it("does not infer wage pressure from local loan shares when the backend says stable", (): void => {
    const team = createTeam({
      finance: 500000,
      wage_budget: 100000,
    });
    const gameState = createGameState({
      teams: [team],
      players: [
        createPlayer({
          id: "loaned-out",
          team_id: "team-2",
          wage: 200000,
          active_loan: {
            parent_team_id: "team-1",
            loan_team_id: "team-2",
            start_date: "2026-08-01",
            end_date: "2027-01-28",
            wage_contribution_pct: 40,
            buy_option_fee: null,
          },
        }),
      ],
    });

    const alerts = getDashboardAlerts(gameState, false, translateDashboardAlert, financeVerdict());
    const alertIds = alerts.map((alert) => alert.id);

    expect(alertIds).not.toContain("wage_pressure");
  });

  it("does not raise a finance crisis from a local cash estimate when the backend is stable", (): void => {
    const gameState = createGameState({
      teams: [createTeam({ finance: 20000, wage_budget: 20000 })],
      players: [createPlayer({ wage: 10000 })],
    });

    const alerts = getDashboardAlerts(
      gameState,
      false,
      translateDashboardAlert,
      financeVerdict({ projectedWeeklyNet: 5200 }),
    );

    expect(alerts.map((alert) => alert.id)).not.toContain("finance_crisis");
  });

  it("waits for the backend verdict before showing finance alerts", (): void => {
    const gameState = createGameState({
      teams: [createTeam({ finance: 20000 })],
      players: [createPlayer({ wage: 10000 })],
    });

    const alerts = getDashboardAlerts(gameState, false, translateDashboardAlert);

    expect(alerts.some((alert) => alert.tab === "Finances")).toBe(false);
  });

  it("raises a crisis when the backend says critical despite a healthy local estimate", (): void => {
    const gameState = createGameState({ teams: [createTeam({ finance: 500000 })] });

    const alerts = getDashboardAlerts(
      gameState,
      false,
      translateDashboardAlert,
      financeVerdict({ runwayStatus: "critical", cashRunwayWeeks: 2 }),
    );

    expect(alerts.map((alert) => alert.id)).toContain("finance_crisis");
  });

  /** Eleven healthy players, and a team whose saved eleven names only the first eight. */
  const partialSavedEleven = () => {
    const positions = [
      "Goalkeeper",
      "Defender",
      "Defender",
      "Defender",
      "Defender",
      "Midfielder",
      "Midfielder",
      "Midfielder",
      "Midfielder",
      "Forward",
      "Forward",
    ];
    const roster = positions.map((position, index) =>
      createPlayer({ id: `p${index + 1}`, position, natural_position: position }),
    );
    const team = createTeam({ starting_xi_ids: roster.slice(0, 8).map((player) => player.id) });
    return { roster, gameState: createGameState({ teams: [team], players: roster }) };
  };

  /**
   * Given a healthy squad of eleven and a saved eleven of only eight, with the backend's lineup
   *       still pending (neither answered nor failed), and a match today
   * When the alerts are built
   * Then the saved eleven is judged, as it was before the lineup was asked for: the incomplete-eleven
   *      and match-day warnings are raised, and nothing says the lineup could not be checked.
   */
  it("judges the saved eleven while the backend's lineup is pending", (): void => {
    const { gameState } = partialSavedEleven();

    const alerts = getDashboardAlerts(gameState, true, translateDashboardAlert);
    const alertIds = alerts.map((alert) => alert.id);

    expect(alertIds).toContain("xi");
    expect(alertIds).toContain("matchxi");
    expect(alertIds).not.toContain("lineup_unavailable");
  });

  /**
   * Given the same partial saved eleven, and the request for the backend's lineup has failed
   * When the alerts are built on a match day
   * Then the dashboard says the lineup could not be checked, and raises neither eleven warning
   *      (nothing is judged on a count it knows is not the side that plays).
   */
  it("says the lineup could not be checked when the request has failed", (): void => {
    const { gameState } = partialSavedEleven();

    const alerts = getDashboardAlerts(
      gameState,
      true,
      translateDashboardAlert,
      null,
      null,
      null,
      true,
    );
    const alertIds = alerts.map((alert) => alert.id);

    expect(alertIds).toContain("lineup_unavailable");
    expect(alertIds).not.toContain("xi");
    expect(alertIds).not.toContain("matchxi");
  });

  /**
   * Given a saved eleven that names an injured starter, and the request for the lineup has failed
   * When the alerts are built
   * Then the injured-starter warning is still raised: it reads the saved eleven, not the lineup.
   */
  it("keeps the injured-starter warning when the lineup request has failed", (): void => {
    const hurt = createPlayer({ id: "hurt", injury: { name: "Hamstring", days_remaining: 5 } });
    const gameState = createGameState({
      teams: [createTeam({ starting_xi_ids: ["hurt"] })],
      players: [hurt],
    });

    const alerts = getDashboardAlerts(
      gameState,
      false,
      translateDashboardAlert,
      null,
      null,
      null,
      true,
    );

    expect(alerts.map((alert) => alert.id)).toContain("injured_xi");
  });

  /**
   * Given a failed attempt the loader has since recovered from (the lineup has answered)
   * When the alerts are built
   * Then nothing says the lineup could not be checked: the answer replaces the warning.
   */
  it("drops the could-not-check alert once the lineup has answered", (): void => {
    const { roster, gameState } = partialSavedEleven();
    const lineup = lineupOf(roster.map((player) => player.id));

    const alerts = getDashboardAlerts(
      gameState,
      false,
      translateDashboardAlert,
      null,
      null,
      lineup,
      true,
    );

    expect(alerts.map((alert) => alert.id)).not.toContain("lineup_unavailable");
  });

  /**
   * Given the same squad of eleven healthy players and a saved eight, with the backend's lineup
   *       answered and naming all eleven as the side it fields
   * When the alerts are built
   * Then there is no incomplete-eleven warning: the side that plays is the backend's, and it is full.
   */
  it("does not warn about an incomplete eleven when the backend's lineup fields all eleven", (): void => {
    const positions = [
      "Goalkeeper",
      "Defender",
      "Defender",
      "Defender",
      "Defender",
      "Midfielder",
      "Midfielder",
      "Midfielder",
      "Midfielder",
      "Forward",
      "Forward",
    ];
    const roster = positions.map((position, index) =>
      createPlayer({ id: `p${index + 1}`, position, natural_position: position }),
    );
    const team = createTeam({ starting_xi_ids: roster.slice(0, 8).map((player) => player.id) });
    const gameState = createGameState({ teams: [team], players: roster });
    const lineup = {
      formation: team.formation,
      slot_positions: [],
      eleven: roster.map((player) => ({ player_id: player.id })),
    };

    const alerts = getDashboardAlerts(gameState, true, translateDashboardAlert, null, null, lineup);

    expect(alerts.map((alert) => alert.id)).not.toContain("xi");
  });
});

describe("clubCompetitionLabel", () => {
  const standing = { competition_id: "league-1", competition_name: "Raw League Name" };
  const translate = (key: string, options?: Record<string, unknown>) =>
    key === "league.template"
      ? `${options?.country} First Division`
      : String(options?.defaultValue ?? key);

  /**
   * Given the backend names the club's league and the game holds that competition with a name key
   * When the sidebar label is built
   * Then it is the translated display name, with the nation filled in.
   */
  it("uses the translated display name of the backend's competition", () => {
    const gameState = {
      competitions: [
        { id: "league-1", name: "Raw", name_key: "league.template", country_id: "BR" },
      ],
    } as unknown as GameStateData;

    expect(clubCompetitionLabel(gameState, standing, translate)).toBe("BR First Division");
  });

  /**
   * Given a career that does not follow the league its club plays in
   * When the sidebar label is built
   * Then it is still the translated name, not the backend's raw one.
   */
  it("translates the name of a league the career does not follow", () => {
    const gameState = {
      active_competition_ids: ["cup-1"],
      competitions: [
        { id: "cup-1", name: "First Cup" },
        { id: "league-1", name: "Raw", name_key: "league.template", country_id: "BR" },
      ],
    } as unknown as GameStateData;

    expect(clubCompetitionLabel(gameState, standing, translate)).toBe("BR First Division");
  });

  /**
   * Given the game carries two competitions and the backend names the second
   * When the sidebar label is built
   * Then it is the second's name, found by the backend's id, not the first competition's.
   */
  it("finds the competition by the backend's id, not by position", () => {
    const gameState = {
      competitions: [
        { id: "cup-1", name: "First Cup" },
        { id: "league-1", name: "The League" },
      ],
    } as unknown as GameStateData;

    expect(clubCompetitionLabel(gameState, standing, translate)).toBe("The League");
  });

  /**
   * Given the backend names a competition the loaded game does not carry
   * When the sidebar label is built
   * Then it falls back to the backend's own name.
   */
  it("falls back to the backend's name when the game has no such competition", () => {
    const gameState = { competitions: [] } as unknown as GameStateData;

    expect(clubCompetitionLabel(gameState, standing, translate)).toBe("Raw League Name");
  });

  /**
   * Given the club has no league table (no standing from the backend)
   * When the sidebar label is built
   * Then there is no label.
   */
  it("has no label without a standing", () => {
    expect(clubCompetitionLabel({} as GameStateData, null, translate)).toBeNull();
  });
});
