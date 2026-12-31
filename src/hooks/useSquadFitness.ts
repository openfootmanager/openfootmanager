import { getSquadFitness, type SquadFitness } from "../services/squadService";
import type { GameStateData } from "../store/gameStore";
import { useClubAnswer } from "./useClubAnswer";

export function useSquadFitness(gameState: GameStateData | null): SquadFitness | null {
  return useClubAnswer(gameState, getSquadFitness, "squad fitness").value;
}
