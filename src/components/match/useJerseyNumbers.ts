import { useMemo } from "react";

import type { GameStateData } from "../../store/gameStore";

/** Shirt numbers by player id: the one mapping every match screen shows a number from. */
export function useJerseyNumbers(players: GameStateData["players"]): Map<string, number> {
  return useMemo(() => {
    const numbers = new Map<string, number>();
    for (const player of players) {
      if (player.jersey_number != null) numbers.set(player.id, player.jersey_number);
    }
    return numbers;
  }, [players]);
}
