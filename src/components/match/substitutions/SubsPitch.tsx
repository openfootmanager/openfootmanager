// The pitch of the substitutions screen: the user's eleven, each ringed in the tone of his condition.
//
// This file is a scaffold for the red tests: it draws nothing yet.
import type { ConditionStatus } from "../../../store/types";
import type { EnginePlayerData } from "../types";

export interface SubsPitchProps {
  formation: string;
  players: EnginePlayerData[];
  sentOff: string[];
  conditionOf: (playerId: string) => ConditionStatus | undefined;
  yellows: Record<string, number>;
  knocks: Record<string, number>;
  numberOf: (playerId: string) => number | null | undefined;
  comingOn: Record<string, { name: string; number: number | null | undefined }>;
  selectedId: string | null;
  onSelect: (playerId: string) => void;
}

export function SubsPitch(_props: SubsPitchProps) {
  return null;
}
