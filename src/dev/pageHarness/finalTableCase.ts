import type { CompetitionsView, FinalTableData } from "../../services/competitionsService";
import type { FixtureData, GameStateData, LeagueData, StandingData } from "../../store/gameStore";
import type { TopScorer } from "../../store/generated/TopScorer";
import { gameState } from "./fixture.generated";
import { type CommandHandlers, UNANSWERED } from "./harnessIpc";

// TypeScript reads the generated object too narrowly: a club without some role gets `undefined` there.
const game = gameState as unknown as GameStateData;

/** One goal for each of a club's last players in turn, every 17 minutes. */
function scorers(clubId: string, goals: number) {
  const players = game.players.filter((player) => player.team_id === clubId).slice(-4);
  return players
    .slice(0, goals)
    .map((player, index) => ({ player_id: player.id, minute: 11 + 17 * index }));
}

/** The same pairings a year earlier, each with a score its number decides. */
function lastSeason(opening: FixtureData[]): FixtureData[] {
  return opening.map((fixture, index) => {
    const home_goals = (index * 7) % 4;
    const away_goals = (index * 5) % 3;
    return {
      ...fixture,
      id: `last-season-${fixture.id}`,
      date: `${Number(fixture.date.slice(0, 4)) - 1}${fixture.date.slice(4)}`,
      status: "Completed",
      result: {
        home_goals,
        away_goals,
        home_scorers: scorers(fixture.home_team_id, home_goals),
        away_scorers: scorers(fixture.away_team_id, away_goals),
      },
    };
  });
}

function rowOf(clubId: string, played: FixtureData[]): StandingData {
  const row = { won: 0, drawn: 0, lost: 0, goals_for: 0, goals_against: 0 };
  for (const { home_team_id, away_team_id, result } of played) {
    if (!result || (home_team_id !== clubId && away_team_id !== clubId)) continue;
    const atHome = home_team_id === clubId;
    const scored = atHome ? result.home_goals : result.away_goals;
    const conceded = atHome ? result.away_goals : result.home_goals;
    row.goals_for += scored;
    row.goals_against += conceded;
    if (scored > conceded) row.won += 1;
    else if (scored === conceded) row.drawn += 1;
    else row.lost += 1;
  }
  return {
    team_id: clubId,
    played: row.won + row.drawn + row.lost,
    points: row.won * 3 + row.drawn,
    ...row,
  };
}

/** In order, as the backend sends a table. Close enough for a made-up season. */
function tableOf(clubs: StandingData[], played: FixtureData[]): StandingData[] {
  const difference = (row: StandingData) => row.goals_for - row.goals_against;
  return clubs
    .map((row) => rowOf(row.team_id, played))
    .sort((a, b) => b.points - a.points || difference(b) - difference(a));
}

/** The backend sends the order; here those level on goals stay as they scored. */
function topScorersOf(played: FixtureData[]): TopScorer[] {
  const goals = new Map<string, number>();
  for (const { result } of played) {
    for (const { player_id } of [
      ...(result?.home_scorers ?? []),
      ...(result?.away_scorers ?? []),
    ]) {
      goals.set(player_id, (goals.get(player_id) ?? 0) + 1);
    }
  }
  return Array.from(goals, ([player_id, count]) => ({ player_id, goals: count }))
    .sort((a, b) => b.goals - a.goals)
    .slice(0, 10);
}

const teamNames = Object.fromEntries(game.teams.map((team) => [team.id, team.name]));

function finalTable(league: LeagueData): FinalTableData {
  const opening = league.fixtures.filter((fixture) => fixture.competition === "League");
  const played = lastSeason(opening);
  return {
    competition: {
      ...league,
      season: league.season - 1,
      fixtures: played,
      standings: tableOf(league.standings, played),
    },
    // The career has one division; the last place is marked so the page shows how one reads.
    zones: { promotion: [], relegation: [league.standings.length] },
    new_season_starts_on: opening.map((fixture) => fixture.date).sort()[0],
    player_names: Object.fromEntries(
      game.players.map((player) => [
        player.id,
        {
          match_name: player.match_name,
          full_name: player.full_name,
          team_id: player.team_id ?? null,
          team_name: teamNames[player.team_id ?? ""] ?? null,
        },
      ]),
    ),
    top_scorers: topScorersOf(played),
  };
}

function competitionsView(league: LeagueData): CompetitionsView {
  return {
    competitions: game.competitions ?? [],
    team_names: teamNames,
    national_team_names: {},
    national_team_name_keys: {},
    player_names: {},
    top_scorers: {},
    world_cup_champions: [],
    manager_team_id: game.manager.team_id,
    user_competition_id: league.id,
    followed_competition_ids: game.followed_competition_ids ?? [],
    final_table_competition_ids: [league.id],
  };
}

/** Tournaments in the weeks between two seasons: the league on last season's final table. */
export function finalTableHandlers(): CommandHandlers {
  const league = game.competitions?.find((competition) => competition.kind === "League");
  if (!league) return {};
  return {
    get_competitions_view: () => competitionsView(league),
    get_final_table: ({ competitionId }) =>
      competitionId === league.id ? finalTable(league) : UNANSWERED,
  };
}
