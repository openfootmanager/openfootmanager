import { describe, expect, it } from "vitest";

import type { ClubAnswer } from "../../hooks/useClubAnswer";
import i18n, { i18nReady } from "../../i18n";
import type { TimeBlocker } from "../../store/generated/TimeBlocker";
import type { GameStateData, MessageData, PlayerData, TeamData } from "../../store/gameStore";
import type { TeamFinanceSnapshotData } from "../../services/financeService";
import type { SquadFitness } from "../../services/squadService";
import {
  getDashboardAlerts,
  getDashboardSearchResults,
  clubCompetitionLabel,
  getManagerTeamName,
  getTodayMatchFixture,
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
      followed_competition_ids: ["comp-1"],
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
      followed_competition_ids: ["followed-cup"],
      league: null,
    } as unknown as Partial<GameStateData>);

    expect(getTodayMatchFixture(gameState)?.id).toBe("unfollowed-match");
  });

  it("returns null when no fixture matches today", (): void => {
    const gameState = createGameState();

    expect(getTodayMatchFixture(gameState)).toBeNull();
  });

  it("returns manager team name", (): void => {
    expect(getManagerTeamName(createGameState())).toBe("Alpha FC");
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

  it("folds player and team names in dashboard search without removing accents", (): void => {
    const gameState = createGameState({
      players: [createPlayer({ full_name: "İlkay", match_name: "I. Şahin" })],
      teams: [
        createTeam({ name: "Strauß", short_name: "STR" }),
        createTeam({ id: "cafe", name: "Café", short_name: "CAF" }),
      ],
    });

    expect(getDashboardSearchResults(gameState, "ilkay").matchedPlayers).toHaveLength(1);
    expect(getDashboardSearchResults(gameState, "strauss").matchedTeams).toHaveLength(1);
    expect(getDashboardSearchResults(gameState, "cafe").matchedTeams).toHaveLength(0);
    expect(getDashboardSearchResults(gameState, "café").matchedTeams).toHaveLength(1);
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
    });

    // The backend counts three players in a critical state (injured ones are not in the squad that
    // can play, so they are not among them).
    const fitness = createSquadFitness({
      exhausted_count: 3,
      critical_count: 3,
      warning: "Critical",
    });
    const alerts = getDashboardAlerts(gameState, true, translateDashboardAlert, {
      fitness,
      blockers: answered([INJURED_STARTER, TEN_HEALTHY]),
      unreadMail: { unread: 4, urgent: 1 },
    });
    const alertIds = alerts.map((alert) => alert.id);

    expect(alertIds).toContain("exhausted");
    expect(alertIds).toContain("injured_xi");
    expect(alertIds).toContain("urgent");
    expect(alertIds).toContain("matchxi");
  });

  /** The two blockers about the eleven, as the backend sends them for two injured of a squad. */
  const INJURED_STARTER: TimeBlocker = {
    id: "injured_xi",
    severity: "warn",
    tab: "Squad",
    text_key: "notifications.blockers.injuredXi",
    text_params: { count: "1", players: "Barbosa" },
  };
  const TEN_HEALTHY: TimeBlocker = {
    id: "incomplete_xi",
    severity: "warn",
    tab: "Squad",
    text_key: "notifications.blockers.incompleteXi",
    text_params: { count: "10" },
  };

  const answered = (value: TimeBlocker[]): ClubAnswer<TimeBlocker[]> => ({ value, settled: true });

  /** The ids of the alerts for a club the backend says `blockers` of, and nothing else to warn of. */
  const alertIdsFor = (blockers: ClubAnswer<TimeBlocker[]>, hasMatchToday = false) =>
    getDashboardAlerts(
      createGameState({ teams: [createTeam()] }),
      hasMatchToday,
      translateDashboardAlert,
      { blockers },
    ).map((alert) => alert.id);

  /**
   * Given a squad where the backend finds an injured starter and only ten healthy players
   * When the dashboard alerts are built
   * Then both are said, each in the backend's own text with its figures, leading to its tab
   */
  it("says every blocker about the eleven in the backend's words", async () => {
    await i18nReady;
    await i18n.changeLanguage("en");

    const alerts = getDashboardAlerts(
      createGameState({ teams: [createTeam()] }),
      false,
      translateDashboardAlert,
      { blockers: answered([INJURED_STARTER, TEN_HEALTHY]) },
    );

    expect(alerts).toEqual([
      {
        id: "injured_xi",
        text: "1 injured player(s) in Starting XI: Barbosa",
        tab: "Squad",
        severity: "warn",
      },
      {
        id: "incomplete_xi",
        text: expect.stringContaining("Starting XI has only 10 healthy players"),
        tab: "Squad",
        severity: "warn",
      },
    ]);
  });

  /**
   * Given a saved eleven that names an injured player, and a backend that finds nothing to settle
   * When the dashboard alerts are built
   * Then there is none about the eleven: the dashboard works out nothing of its own
   */
  it("does not judge the saved eleven for itself", (): void => {
    const hurt = createPlayer({ id: "hurt", injury: { name: "Hamstring", days_remaining: 5 } });
    const gameState = createGameState({
      teams: [createTeam({ starting_xi_ids: ["hurt"] })],
      players: [hurt],
    });

    const alerts = getDashboardAlerts(gameState, true, translateDashboardAlert, {
      blockers: answered([]),
    });

    expect(alerts).toEqual([]);
  });

  /**
   * Given a club with fewer than eleven contracted players, which the backend says in place of an
   *       incomplete eleven
   * When the dashboard alerts are built
   * Then it is shown, so a side that cannot be fielded never reads as ready
   */
  it("says the squad is too small to field a side", (): void => {
    const tooFew: TimeBlocker = {
      id: "squad_size_crisis",
      severity: "warn",
      tab: "Squad",
      text_key: "notifications.blockers.squadSizeCrisis",
      text_params: { count: "9" },
    };

    expect(alertIdsFor(answered([tooFew]))).toEqual(["squad_size_crisis"]);
  });

  /**
   * Given a backend that is stopped by a contract and by nothing about the eleven
   * When the dashboard alerts are built
   * Then the contract is left to Continue, which names it when pressed
   */
  it("leaves a blocker about a contract to Continue", (): void => {
    const contract: TimeBlocker = {
      id: "key_contract_risk",
      severity: "warn",
      tab: "Squad",
      text_key: "notifications.blockers.keyContractRisk",
      text_params: { count: "1", players: "Barbosa" },
    };

    expect(alertIdsFor(answered([contract]))).toEqual([]);
  });

  /**
   * Given a match today and a side the backend says cannot be filled with healthy players
   * When the dashboard alerts are built
   * Then the match-day reminder is raised beside it
   */
  it("reminds of today's match when the eleven is not healthy", (): void => {
    expect(alertIdsFor(answered([TEN_HEALTHY]), true)).toEqual(["incomplete_xi", "matchxi"]);
  });

  /**
   * Given a match today and an injured starter the squad has healthy players to replace
   * When the dashboard alerts are built
   * Then there is no match-day reminder: the side that plays is full
   */
  it("gives no match-day reminder when only a starter is injured", (): void => {
    expect(alertIdsFor(answered([INJURED_STARTER]), true)).toEqual(["injured_xi"]);
  });

  /**
   * Given the backend's first answer still on its way
   * When the dashboard alerts are built
   * Then nothing is said of the eleven yet, not even that it could not be checked
   */
  it("says nothing of the eleven while the answer is on its way", (): void => {
    expect(alertIdsFor({ value: null, settled: false }, true)).toEqual([]);
  });

  /**
   * Given a request that came back with a failure, on a match day
   * When the dashboard alerts are built
   * Then it says the eleven could not be checked: silence would read as all clear
   */
  it("says the eleven could not be checked when the request failed", (): void => {
    expect(alertIdsFor({ value: null, settled: true }, true)).toEqual(["lineup_unavailable"]);
  });

  /** The ids of the alerts for a club whose squad is as fit as `fitness` says. */
  const fitnessAlertIds = (fitness: Partial<SquadFitness>) =>
    getDashboardAlerts(createGameState({ teams: [createTeam()] }), false, translateDashboardAlert, {
      fitness: createSquadFitness(fitness),
    }).map((alert) => alert.id);

  /**
   * Given the staff's urgent warning over two critical players, as it would be if the backend's
   *       rule asked for two
   * When the dashboard alerts are built
   * Then the tired squad is warned of: the dashboard has no number of its own to hold against it
   */
  it("warns of a tired squad when the staff do, whatever the count", (): void => {
    expect(fitnessAlertIds({ critical_count: 2, warning: "Critical" })).toEqual(["exhausted"]);
  });

  /**
   * Given five exhausted players, one of them critical, which the staff warn of without urgency
   * When the dashboard alerts are built
   * Then there is no alert: it is about players in a critical state, and the staff's milder
   *      warning is not
   */
  it("leaves the staff's milder warning to the inbox", (): void => {
    expect(fitnessAlertIds({ exhausted_count: 5, critical_count: 1, warning: "Warning" })).toEqual(
      [],
    );
  });

  /**
   * Given a game on screen with an unread urgent message, and a backend that counts none urgent
   * When the dashboard alerts are built
   * Then none is about mail: the dashboard counts none of its own
   */
  it("does not count the urgent mail for itself", (): void => {
    const gameState = createGameState({
      messages: [createMessage({ id: "urgent-1", priority: "Urgent", read: false })],
    });

    const alerts = getDashboardAlerts(gameState, false, translateDashboardAlert, {
      unreadMail: { unread: 1, urgent: 0 },
    });

    expect(alerts).toEqual([]);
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

    const alerts = getDashboardAlerts(gameState, false, translateDashboardAlert, {
      finances: financeVerdict({
        runwayStatus: "critical",
        cashRunwayWeeks: 2,
        wageBudgetStatus: "critical",
        wageBudgetUsagePercent: 120,
      }),
    });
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
            previous_seasons_minutes: 0,
            previous_seasons_appearances: 0,
          },
        }),
      ],
    });

    const alerts = getDashboardAlerts(gameState, false, translateDashboardAlert, {
      finances: financeVerdict(),
    });
    const alertIds = alerts.map((alert) => alert.id);

    expect(alertIds).not.toContain("wage_pressure");
  });

  it("does not raise a finance crisis from a local cash estimate when the backend is stable", (): void => {
    const gameState = createGameState({
      teams: [createTeam({ finance: 20000, wage_budget: 20000 })],
      players: [createPlayer({ wage: 10000 })],
    });

    const alerts = getDashboardAlerts(gameState, false, translateDashboardAlert, {
      finances: financeVerdict({ projectedWeeklyNet: 5200 }),
    });

    expect(alerts.map((alert) => alert.id)).not.toContain("finance_crisis");
  });

  it("waits for the backend verdict before showing finance alerts", (): void => {
    const gameState = createGameState({
      teams: [createTeam({ finance: 20000 })],
      players: [createPlayer({ wage: 10000 })],
    });

    const alerts = getDashboardAlerts(gameState, false, translateDashboardAlert, {});

    expect(alerts.some((alert) => alert.tab === "Finances")).toBe(false);
  });

  it("raises a crisis when the backend says critical despite a healthy local estimate", (): void => {
    const gameState = createGameState({ teams: [createTeam({ finance: 500000 })] });

    const alerts = getDashboardAlerts(gameState, false, translateDashboardAlert, {
      finances: financeVerdict({ runwayStatus: "critical", cashRunwayWeeks: 2 }),
    });

    expect(alerts.map((alert) => alert.id)).toContain("finance_crisis");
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
      followed_competition_ids: ["cup-1"],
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
