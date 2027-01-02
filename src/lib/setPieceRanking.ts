import type { RankedTaker } from "../store/generated/RankedTaker";

/**
 * `players` in the order the backend ranks them for a job, each with his score; the players it does
 * not rank may not do it and are left out. With no answer yet, they stay as they are, unscored.
 */
export function inRankedOrder<P extends { id: string }>(
  players: readonly P[],
  ranking: readonly RankedTaker[] | undefined,
): (P & { score: number | null })[] {
  if (!ranking) return players.map((player) => ({ ...player, score: null }));
  const playersById = new Map(players.map((player) => [player.id, player]));
  return ranking.flatMap(({ player_id, score }) => {
    const player = playersById.get(player_id);
    return player ? [{ ...player, score }] : [];
  });
}
