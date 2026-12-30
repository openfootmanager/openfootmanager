import type { PositionTable } from "../../lib/positionTable";
import { getPlayerWeeklyWageCommitment } from "../../lib/finance";
import type { GamePlayerData, GameStateData, TeamData } from "../../store/gameStore";

import type { ClubLeagueStanding, TeamProfileViewModel } from "./TeamProfile.types";

function sortRoster(players: GamePlayerData[], positions: PositionTable): GamePlayerData[] {
  return [...players].sort((leftPlayer, rightPlayer) => {
    return positions.lineRankOf(leftPlayer.position) - positions.lineRankOf(rightPlayer.position);
  });
}

function squadWages(game: GameStateData, teamId: string): number | null {
  if (game.manager.team_id !== teamId) return null;
  let total = 0;
  for (const player of game.players) {
    const commitment = getPlayerWeeklyWageCommitment(player, teamId);
    if (commitment === null) return null;
    total += commitment;
  }
  return total;
}

export function buildTeamProfileViewModel(
  team: TeamData,
  gameState: GameStateData,
  leagueStanding: ClubLeagueStanding | null,
  positions: PositionTable,
): TeamProfileViewModel {
  const roster = sortRoster(
    gameState.players.filter((player) => player.team_id === team.id),
    positions,
  );

  return {
    roster,
    totalWages: squadWages(gameState, team.id),
    totalValue: roster.reduce((sum, player) => sum + player.market_value, 0),
    manager: gameState.manager.team_id === team.id ? gameState.manager : null,
    leaguePos: leagueStanding?.league_pos ?? 0,
    standings: leagueStanding?.standing ?? null,
  };
}
