import { fireEvent, render, screen } from "@testing-library/react";
import { beforeAll, describe, expect, it, vi } from "vitest";

import i18n, { i18nReady } from "../../i18n";
import { fetchNewsFeed } from "../../services/newsService";
import type { GameStateData, NewsArticle } from "../../store/gameStore";
import NewsTab from "./NewsTab";
import { createSeasonContext, createTeam } from "../../test-utils/factories";

vi.mock("../../services/newsService", () => ({
  fetchNewsFeed: vi.fn().mockRejectedValue(new Error("Feed unavailable")),
}));

beforeAll(async () => {
  await i18nReady;
  await i18n.changeLanguage("en");
});

function createNewsArticle(overrides: Partial<NewsArticle> = {}): NewsArticle {
  return {
    id: "news-1",
    headline: "League headline",
    body: "Longer body text",
    source: "OpenFoot Times",
    date: "2026-08-01",
    category: "LeagueRoundup",
    team_ids: ["team-1", "team-2"],
    player_ids: [],
    match_score: null,
    read: false,
    ...overrides,
  };
}

function awardsArticle(division: Record<string, string> = {}): NewsArticle {
  return createNewsArticle({
    id: "season_awards_6",
    awards_season: 6,
    category: "Editorial",
    date: "2026-05-20",
    headline_key: "be.news.seasonAwards.headline",
    body_key: "be.news.seasonAwards.bodyGoldenBootOnly",
    team_ids: ["team-1"],
    i18n_params: {
      season: "6",
      goldenBootWinner: "Victor Vale",
      goldenBootTeam: "Alpha FC",
      goldenBootGoals: "24",
      ...division,
    },
  });
}

function createGameState(news: NewsArticle[]): GameStateData {
  return {
    season_context: createSeasonContext(),
    clock: {
      current_date: "2026-08-01T00:00:00Z",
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
    teams: [createTeam(), createTeam({ id: "team-2", name: "Beta FC", short_name: "BET" })],
    players: [],
    staff: [],
    messages: [],
    news,
    league: null,
    scouting_assignments: [],
    board_objectives: [],
  };
}

describe("NewsTab", () => {
  it("renders the empty state when there is no news", () => {
    render(<NewsTab gameState={createGameState([])} onSelectTeam={vi.fn()} />);

    expect(screen.getByText("No news articles yet.")).toBeInTheDocument();
    expect(screen.getByText("News will appear as the season progresses.")).toBeInTheDocument();
  });

  it("opens article detail and routes team clicks from the detail footer", () => {
    const onSelectTeam = vi.fn();

    render(
      <NewsTab gameState={createGameState([createNewsArticle()])} onSelectTeam={onSelectTeam} />,
    );

    fireEvent.click(screen.getByRole("button", { name: /League headline/i }));

    expect(screen.getByText("Back to News")).toBeInTheDocument();
    expect(screen.getAllByRole("button", { name: "Alpha FC" }).length).toBeGreaterThan(0);

    fireEvent.click(screen.getAllByRole("button", { name: "Alpha FC" })[0]);

    expect(onSelectTeam).toHaveBeenCalledWith("team-1");
  });

  it("offers linked-team context menu actions on article cards", () => {
    const onSelectTeam = vi.fn();

    render(
      <NewsTab gameState={createGameState([createNewsArticle()])} onSelectTeam={onSelectTeam} />,
    );

    fireEvent.contextMenu(screen.getByTestId("news-article-news-1"));
    fireEvent.click(screen.getByRole("menuitem", { name: "View team: Beta FC" }));

    expect(onSelectTeam).toHaveBeenCalledWith("team-2");
  });

  it("filters dedicated transfer roundup articles by category", () => {
    render(
      <NewsTab
        gameState={createGameState([
          createNewsArticle({
            id: "news-transfer-roundup",
            headline: "Transfer roundup headline",
            category: "TransferRoundup",
          }),
          createNewsArticle({
            id: "news-league-roundup",
            headline: "League roundup headline",
            category: "LeagueRoundup",
            date: "2026-07-31",
          }),
        ])}
        onSelectTeam={vi.fn()}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "Transfer Roundup" }));

    expect(screen.getByRole("button", { name: /Transfer roundup headline/i })).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /League roundup headline/i }),
    ).not.toBeInTheDocument();
  });

  it("hides future-dated articles in the gameState fallback", () => {
    render(
      <NewsTab
        gameState={createGameState([
          createNewsArticle({
            id: "news-now",
            headline: "Today headline",
            date: "2026-08-01",
          }),
          createNewsArticle({
            id: "news-kickoff",
            headline: "World Cup kickoff headline",
            date: "2026-12-01",
          }),
        ])}
        onSelectTeam={vi.fn()}
      />,
    );

    expect(screen.getByRole("button", { name: /Today headline/i })).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /World Cup kickoff headline/i }),
    ).not.toBeInTheDocument();
  });

  /** Given the second division champions have gone up, when their awards open from the feed,
   * then the ceremony names the second division in the player's language. */
  it("keeps the second division on the champions' awards after promotion", async () => {
    const game = createGameState([]);
    game.teams[0].country = "IE";
    game.teams[0].history = [
      {
        season: 6,
        competition_id: "ie-2",
        league_position: 1,
        played: 2,
        won: 2,
        drawn: 0,
        lost: 0,
        goals_for: 4,
        goals_against: 1,
      },
    ];
    game.competitions = [
      {
        id: "ie-1",
        name: "Ireland First Division",
        season: 7,
        participant_ids: ["team-1"],
        fixtures: [],
        standings: [],
      },
    ];
    vi.mocked(fetchNewsFeed).mockResolvedValueOnce({
      articles: [
        awardsArticle({
          competitionId: "ie-2",
          competition: "Division Two",
          competitionKey: "tournaments.competitions.secondDivision",
          competitionCountry: "IE",
          competitionSeason: "6",
        }),
      ],
      team_names: { "team-1": "Alpha FC" },
    });
    render(<NewsTab gameState={game} />);
    fireEvent.click(await screen.findByRole("button", { name: /Season 6 Awards/ }));
    expect(
      screen.getByRole("heading", { name: "Season 6 in Ireland Second Division" }),
    ).toBeInTheDocument();
  });

  /** Given a move from England to Brazil, when last season's awards open from local news,
   * then the old club's league keeps its name even if it has since been renamed. */
  it("keeps the old league name after a job abroad", () => {
    const game = createGameState([
      awardsArticle({ competitionId: "eng", competition: "County League" }),
    ]);
    game.manager.team_id = "team-2";
    game.manager.career_history = [
      {
        team_id: "team-1",
        team_name: "Alpha FC",
        start_date: "2025-07-01",
        end_date: "2026-06-30",
        matches: 38,
        wins: 22,
        draws: 10,
        losses: 6,
        best_league_position: 2,
      },
    ];
    game.teams[1].country = "BR";
    game.competitions = [
      {
        id: "bra",
        name: "Liga Brasil",
        country_id: "BR",
        season: 7,
        participant_ids: ["team-2"],
        fixtures: [],
        standings: [],
      },
      {
        id: "eng",
        name: "Renamed League",
        country_id: "GB",
        season: 7,
        participant_ids: ["team-1"],
        fixtures: [],
        standings: [],
      },
    ];
    render(<NewsTab gameState={game} />);
    fireEvent.click(screen.getByRole("button", { name: /Season 6 Awards/ }));
    expect(screen.getByRole("heading", { name: "Season 6 in County League" })).toBeInTheDocument();
  });

  /** Given an older save with no division on the article, when the awards open,
   * then the season and winner appear without the manager's current league. */
  it("shows the season alone for an old article with no division", () => {
    const game = createGameState([awardsArticle()]);
    game.league = {
      id: "de-1",
      name: "Germany First Division",
      season: 7,
      fixtures: [],
      standings: [],
    };
    render(<NewsTab gameState={game} />);
    fireEvent.click(screen.getByRole("button", { name: /Season 6 Awards/ }));
    expect(screen.getByRole("heading", { name: "Season 6" })).toBeInTheDocument();
    expect(screen.getByText("Victor Vale")).toBeInTheDocument();
  });

  /** Given a manager who has never had a club, when an awards article opens, then no league is named. */
  it("shows no fallback league for a manager who never had a club", () => {
    const game = createGameState([
      createNewsArticle({
        id: "season_awards_6",
        awards_season: 6,
        headline: "Season awards night",
        category: "Editorial",
      }),
    ]);
    game.manager = { ...game.manager, team_id: null, career_history: [] };
    game.league = { id: "league-de", name: "Germany First Division" } as GameStateData["league"];
    render(<NewsTab gameState={game} onSelectTeam={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: /Season awards night/i }));
    expect(screen.getByRole("heading", { name: "Season 6" })).toBeInTheDocument();
  });

  it("opens the dedicated awards ceremony page from a season awards article", () => {
    render(
      <NewsTab
        gameState={createGameState([
          createNewsArticle({
            id: "season_awards_6",
            awards_season: 6,
            headline: "Season awards night",
            category: "Editorial",
            i18n_params: {
              season: "6",
              leagueName: "Premier League",
              goldenBootWinner: "Victor Vale",
              goldenBootGoals: "24",
              goldenBootTeam: "Alpha FC",
              potyWinner: "Victor Vale",
              potyRating: "7.8",
              potyTeam: "Alpha FC",
              managerWinner: "Jane Doe",
              managerTeam: "Alpha FC",
            },
          }),
        ])}
        onSelectTeam={vi.fn()}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: /Season awards night/i }));

    expect(screen.getByText("Awards Ceremony")).toBeInTheDocument();
  });

  /**
   * Given an article that the backend does not say presents a season's awards, whatever its id
   * When it is opened
   * Then it reads as an ordinary article, not as the awards ceremony
   */
  it("opens an article as the ceremony only when the backend gives its season", () => {
    const article = createNewsArticle({
      id: "season_awards_6",
      awards_season: null,
      headline: "Season awards night",
    });
    render(<NewsTab gameState={createGameState([article])} onSelectTeam={vi.fn()} />);

    fireEvent.click(screen.getByRole("button", { name: /Season awards night/i }));

    expect(screen.queryByText("Awards Ceremony")).not.toBeInTheDocument();
  });
});
