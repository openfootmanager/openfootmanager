import { createGameState } from "../components/transfers/TransfersTab.testFixtures";
import type { CompetitionsView, FinalTableData } from "../services/competitionsService";
import type { FixtureData, GameStateData, LeagueData } from "../store/gameStore";
import { createSeasonContext, createTeam } from "./factories";
import { retiredName } from "./matchReport";

export function row(team_id: string, won: number) {
  const lost = 2 - won;
  return {
    team_id,
    played: 2,
    won,
    drawn: 0,
    lost,
    goals_for: won,
    goals_against: lost,
    points: won * 3,
  };
}

export function match(over: Partial<FixtureData>): FixtureData {
  return {
    competitive: true,
    advancing_team_id: null,
    id: "new-opener",
    matchday: 1,
    date: "2027-04-15",
    home_team_id: "east",
    away_team_id: "west",
    competition: "League",
    status: "Scheduled",
    result: null,
    ...over,
  };
}

/** A league of East Borough and West Town drawn up for its 2027 season, with nothing played. */
export function renewed(id: string, name: string): LeagueData {
  return {
    id,
    name,
    season: 2027,
    kind: "League",
    participant_ids: ["east", "west"],
    fixtures: [match({})],
    standings: [
      { ...row("east", 0), played: 0, lost: 0, goals_against: 0 },
      { ...row("west", 0), played: 0, lost: 0, goals_against: 0 },
    ],
  };
}

/** Its 2026 season: West Town won both matches and East Borough went down. */
export function finalTable(id: string, name: string): FinalTableData {
  return {
    competition: {
      ...renewed(id, name),
      season: 2026,
      standings: [row("west", 2), row("east", 0)],
      fixtures: [
        match({
          id: "last-match",
          matchday: 2,
          date: "2026-12-04",
          status: "Completed",
          result: {
            home_goals: 0,
            away_goals: 1,
            home_scorers: [],
            away_scorers: [{ player_id: "retired", minute: 14 }],
          },
        }),
      ],
    },
    zones: { promotion: [], relegation: [2] },
    new_season_starts_on: "2027-04-15",
    player_names: { retired: retiredName("Ana Gol") },
    top_scorers: [{ player_id: "retired", goals: 1 }],
  };
}

const ownLeague: LeagueData = {
  id: "own",
  name: "Premier League",
  season: 2026,
  kind: "League",
  participant_ids: ["team-1", "team-2"],
  fixtures: [],
  standings: [row("team-1", 1), row("team-2", 1)],
};

/** The career follows `ownLeague` alone; `others` are the rest of the world's leagues. */
export function career(others: LeagueData[], own = ownLeague): GameStateData {
  const game = createGameState();
  game.career_token = 7;
  game.manager.team_id = "team-1";
  game.teams = [
    createTeam({ id: "team-1", name: "Alpha FC" }),
    createTeam({ id: "team-2", name: "Beta FC" }),
    createTeam({ id: "east", name: "East Borough" }),
    createTeam({ id: "west", name: "West Town" }),
  ];
  game.season_context = createSeasonContext({ phase: "InSeason" });
  game.league = own;
  game.competitions = [own, ...others];
  game.followed_competition_ids = [own.id];
  return game;
}

/** The backend's list of `game`'s competitions, with the leagues `finalTableIds` on a final table. */
export function viewOf(game: GameStateData, finalTableIds: string[]): CompetitionsView {
  return {
    competitions: game.competitions ?? [],
    team_names: Object.fromEntries(game.teams.map((team) => [team.id, team.name])),
    national_team_names: {},
    national_team_name_keys: {},
    player_names: {},
    top_scorers: {},
    world_cup_champions: [],
    manager_team_id: "team-1",
    user_competition_id: "own",
    followed_competition_ids: ["own"],
    final_table_competition_ids: finalTableIds,
  };
}
