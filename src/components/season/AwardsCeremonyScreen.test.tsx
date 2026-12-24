import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type {
  GameStateData,
  ManagerData,
  NewsArticle,
  PlayerData,
  TeamData,
} from "../../store/gameStore";
import type { SeasonAwardsData } from "../../store/types";
import AwardsCeremonyScreen from "./AwardsCeremonyScreen";
import { createSeasonContext } from "../../test-utils/factories";

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, params?: Record<string, string | number>) => {
      if (key === "awardsCeremony.title") return "Awards Ceremony";
      if (key === "awardsCeremony.subtitle") return `Season ${params?.season} in ${params?.league}`;
      if (key === "tournaments.competitions.firstDivision")
        return `${params?.country} Erste Division`;
      if (key === "nations.de") return "Deutschland";
      if (key === "awardsCeremony.managerOfSeason") return "Manager of the Season";
      if (key === "awardsCeremony.goldenBoot") return "Golden Boot";
      if (key === "awardsCeremony.playerOfYear") return "Player of the Year";
      if (key === "awardsCeremony.continue") return "Continue to dashboard";
      if (key === "awardsCeremony.back") return "Back to news";
      if (key === "awardsCeremony.goals") return "Goals";
      if (key === "awardsCeremony.rating") return "Rating";
      if (key === "awardsCeremony.winRate") return "Win rate";
      if (key === "awardsCeremony.record") return "Record";
      if (key === "common.freeAgent") return "Free agent";
      return key;
    },
    i18n: { language: "en" },
  }),
}));

function createTeam(overrides: Partial<TeamData> = {}): TeamData {
  return {
    id: "team-1",
    name: "Alpha FC",
    short_name: "ALP",
    country: "ENG",
    city: "London",
    stadium_name: "Alpha Ground",
    stadium_capacity: 30000,
    finance: 1000000,
    manager_id: "manager-1",
    reputation: 650,
    wage_budget: 500000,
    transfer_budget: 750000,
    season_income: 0,
    season_expenses: 0,
    formation: "4-3-3",
    play_style: "Balanced",
    training_focus: "General",
    training_intensity: "Balanced",
    training_schedule: "Balanced",
    founded_year: 1900,
    colors: { primary: "#000000", secondary: "#ffffff" },
    starting_xi_ids: [],
    form: [],
    history: [],
    ...overrides,
  };
}

function createPlayer(overrides: Partial<PlayerData> = {}): PlayerData {
  return {
    id: "player-1",
    match_name: "V. Vale",
    full_name: "Victor Vale",
    date_of_birth: "1994-01-01",
    nationality: "ENG",
    football_nation: "ENG",
    position: "Forward",
    natural_position: "Forward",
    alternate_positions: [],
    training_focus: null,
    attributes: {
      pace: 60,
      stamina: 60,
      strength: 60,
      agility: 60,
      passing: 60,
      shooting: 60,
      tackling: 60,
      dribbling: 60,
      defending: 60,
      positioning: 60,
      vision: 60,
      decisions: 60,
      composure: 60,
      aggression: 60,
      teamwork: 60,
      leadership: 60,
      handling: 20,
      reflexes: 20,
      aerial: 60,
    },
    condition: 100,
    morale: 80,
    injury: null,
    team_id: "team-1",
    retired: false,
    contract_end: "2027-06-30",
    wage: 0,
    market_value: 0,
    stats: {
      appearances: 30,
      goals: 24,
      assists: 10,
      clean_sheets: 0,
      yellow_cards: 0,
      red_cards: 0,
      avg_rating: 7.8,
      minutes_played: 2500,
    },
    career: [],
    transfer_listed: false,
    loan_listed: false,
    transfer_offers: [],
    traits: [],
    ovr: 82,
    potential: 84,
    ...overrides,
  };
}

function createManager(overrides: Partial<ManagerData> = {}): ManagerData {
  return {
    id: "manager-1",
    first_name: "Jane",
    last_name: "Doe",
    display_name: "Jane Doe",
    date_of_birth: "1980-01-01",
    nationality: "ENG",
    football_nation: "ENG",
    reputation: 72,
    satisfaction: 63,
    fan_approval: 61,
    team_id: "team-1",
    career_stats: {
      matches_managed: 38,
      wins: 25,
      draws: 8,
      losses: 5,
      trophies: 2,
      best_finish: 1,
    },
    career_history: [],
    ...overrides,
  };
}

function createGameState(): GameStateData {
  return {
    season_context: createSeasonContext(),
    clock: {
      current_date: "2026-08-10T00:00:00Z",
      start_date: "2026-07-01T00:00:00Z",
    },
    manager: createManager(),
    managers: [createManager()],
    teams: [createTeam()],
    players: [createPlayer()],
    staff: [],
    messages: [],
    news: [],
    league: null,
    scouting_assignments: [],
    board_objectives: [],
  };
}

function createAwards(): SeasonAwardsData {
  return {
    golden_boot: [
      {
        player_id: "player-1",
        player_name: "Victor Vale",
        team_id: "team-1",
        team_name: "Alpha FC",
        value: 24,
      },
    ],
    assist_king: [],
    player_of_year: [
      {
        player_id: "player-1",
        player_name: "Victor Vale",
        team_id: "team-1",
        team_name: "Alpha FC",
        value: 7.8,
      },
    ],
    clean_sheet_king: [],
    most_appearances: [],
    young_player: [],
    manager_of_season: [
      {
        manager_id: "manager-1",
        manager_name: "Jane Doe",
        team_id: "team-1",
        team_name: "Alpha FC",
        value: 79,
        win_rate: 66,
      },
    ],
  };
}

describe("AwardsCeremonyScreen", () => {
  it("renders marquee winners including manager of the season", () => {
    render(
      <AwardsCeremonyScreen
        season={6}
        leagueName="Premier League"
        gameState={createGameState()}
        awards={createAwards()}
      />,
    );

    expect(screen.getByText("Awards Ceremony")).toBeInTheDocument();
    expect(screen.getAllByText("Manager of the Season").length).toBeGreaterThan(0);
    expect(screen.getByText("Jane Doe")).toBeInTheDocument();
    expect(screen.getAllByText("Victor Vale").length).toBeGreaterThan(0);
  });

  /**
   * Given a golden boot won by a player at no club (team id empty, whatever name was stored)
   * When the ceremony is drawn
   * Then the team line is the translated "free agent", not the stored literal or an empty line.
   */
  it("words a winner at no club as a free agent", () => {
    const awards = createAwards();
    awards.golden_boot = [
      { player_id: "player-1", player_name: "Victor Vale", team_id: "", team_name: "", value: 24 },
    ];
    awards.player_of_year = [];

    render(
      <AwardsCeremonyScreen
        season={6}
        leagueName="Premier League"
        gameState={createGameState()}
        awards={awards}
      />,
    );

    expect(screen.getByText("Free agent")).toBeInTheDocument();
  });

  /**
   * Given an article-only winner at no club, while a real club happens to carry the same name as
   *      the translated label
   * When the ceremony is drawn with a team-selection handler
   * Then the winner's team line is not a link to that club: the marker, not the display label,
   *      says "no club".
   */
  it("does not link an article-only winner at no club to a club named like the label", () => {
    const base = createGameState();
    const gameState = {
      ...base,
      teams: [...base.teams, createTeam({ id: "team-9", name: "Free agent" })],
    };
    const article = {
      id: "season_awards_6",
      category: "Editorial",
      i18n_params: {
        season: "6",
        goldenBootWinner: "Victor Vale",
        goldenBootTeam: "common.freeAgent",
        goldenBootGoals: "24",
      },
    } as unknown as NewsArticle;

    render(
      <AwardsCeremonyScreen
        season={6}
        leagueName="Premier League"
        gameState={gameState}
        article={article}
        onSelectTeam={vi.fn()}
      />,
    );

    expect(screen.getByText("Free agent")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Free agent" })).toBeNull();
  });

  /**
   * Given the awards of a season in a league stored under its English template name
   * When the ceremony subtitle is drawn
   * Then the league is named through the competition's name key and country, as every screen does.
   */
  it("names the league in the subtitle through its name key", () => {
    const base = createGameState();
    const gameState = {
      ...base,
      competitions: [
        {
          id: "league-de",
          name: "Germany First Division",
          name_key: "tournaments.competitions.firstDivision",
          country_id: "DE",
          season: 6,
        },
      ],
    } as unknown as GameStateData;

    render(
      <AwardsCeremonyScreen
        season={6}
        leagueName="Germany First Division"
        competitionId="league-de"
        gameState={gameState}
        awards={createAwards()}
      />,
    );

    expect(screen.getByText("Season 6 in Deutschland Erste Division")).toBeInTheDocument();
  });

  it("routes winner interactions and renders ceremony actions", () => {
    const onSelectPlayer = vi.fn();
    const onSelectTeam = vi.fn();
    const onContinue = vi.fn();

    render(
      <AwardsCeremonyScreen
        season={6}
        leagueName="Premier League"
        gameState={createGameState()}
        awards={createAwards()}
        onSelectPlayer={onSelectPlayer}
        onSelectTeam={onSelectTeam}
        onContinue={onContinue}
      />,
    );

    fireEvent.click(screen.getAllByRole("button", { name: "Victor Vale" })[0]!);
    fireEvent.click(screen.getAllByRole("button", { name: "Alpha FC" })[0]!);
    fireEvent.click(screen.getByRole("button", { name: "Continue to dashboard" }));

    expect(onSelectPlayer).toHaveBeenCalledWith("player-1");
    expect(onSelectTeam).toHaveBeenCalledWith("team-1");
    expect(onContinue).toHaveBeenCalled();
  });

  it("renders non-interactive winner names when selection handlers are missing", () => {
    render(
      <AwardsCeremonyScreen
        season={6}
        leagueName="Premier League"
        gameState={createGameState()}
        awards={createAwards()}
      />,
    );

    expect(screen.queryByRole("button", { name: "Victor Vale" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Alpha FC" })).not.toBeInTheDocument();
    expect(screen.getAllByText("Victor Vale").length).toBeGreaterThan(0);
  });
  // Given an unrated season with an empty POTY list, when the ceremony renders, then its card and badge are hidden.
  it("hides the empty player-of-year card and badge while keeping other winners", () => {
    const awards = createAwards();
    awards.player_of_year = [];
    render(
      <AwardsCeremonyScreen
        season={2026}
        leagueName="League"
        gameState={createGameState()}
        awards={awards}
      />,
    );
    expect(screen.queryByText("Player of the Year")).not.toBeInTheDocument();
    expect(screen.getAllByText("Golden Boot")).toHaveLength(2);
    expect(screen.getAllByText("Manager of the Season")).toHaveLength(2);
    expect(screen.queryByText("Rating")).not.toBeInTheDocument();
  });

  // Given a season partly settled by scoreline, so with a manager award and no player award, when the
  // ceremony renders, then only the manager's card and badge are there.
  it("shows only the manager when a season has no player awards", () => {
    const awards = createAwards();
    awards.golden_boot = [];
    awards.player_of_year = [];
    render(
      <AwardsCeremonyScreen
        season={2026}
        leagueName="League"
        gameState={createGameState()}
        awards={awards}
      />,
    );
    expect(screen.getAllByText("Manager of the Season")).toHaveLength(2);
    expect(screen.queryByText("Golden Boot")).not.toBeInTheDocument();
    expect(screen.queryByText("Goals")).not.toBeInTheDocument();
    expect(screen.queryByText("Player of the Year")).not.toBeInTheDocument();
  });

  // Given an older news article without a POTY winner, when opened, then it has no empty rating card.
  it("hides the player-of-year card when no awards or article winner exist", () => {
    render(
      <AwardsCeremonyScreen season={2026} leagueName="League" gameState={createGameState()} />,
    );
    expect(screen.queryByText("Player of the Year")).not.toBeInTheDocument();
  });
  /**
   * Given a season-awards article with no stored awards (the route a News article opens), whose
   *      Golden Boot winner was at no club: the team param is the free-agent key, the legacy English
   *      literal an older article stored, or empty
   * When the ceremony is drawn from the article alone
   * Then the team line says "free agent" for each, never the literal or an empty line.
   */
  it.each([
    ["the free-agent key", "common.freeAgent"],
    ["the legacy English literal", "Free Agent"],
    ["an empty name", ""],
  ])("words an article-only winner at no club as a free agent: %s", (_case, teamParam) => {
    const article = {
      id: "season_awards_6",
      category: "Editorial",
      i18n_params: {
        season: "6",
        goldenBootWinner: "Victor Vale",
        goldenBootTeam: teamParam,
        goldenBootGoals: "24",
      },
    } as unknown as NewsArticle;

    render(
      <AwardsCeremonyScreen
        season={6}
        leagueName="Premier League"
        gameState={createGameState()}
        article={article}
      />,
    );

    expect(screen.getByText("Free agent")).toBeInTheDocument();
    expect(screen.queryByText("Free Agent")).toBeNull();
  });
});
