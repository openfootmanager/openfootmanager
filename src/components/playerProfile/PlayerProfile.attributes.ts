import type { GamePlayerData } from "../../store/gameStore";
import { naturalPositionOf } from "../../lib/positions";

// Shared with PlayerProfile.tsx / the radar chart so attribute grouping and
// radar keys agree on who is a goalkeeper. Prefers natural_position (same as
// primaryPosition in PlayerProfile) so temporary re-deployments don't hide GK
// attributes from a natural keeper's card.
export function isGoalkeeper(player: GamePlayerData): boolean {
  return naturalPositionOf(player) === "Goalkeeper";
}
