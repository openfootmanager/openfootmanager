// The two tables of the substitutions screen: the eleven on the pitch and the bench.
//
// This file is a scaffold for the red tests: it draws nothing yet.
import type { ConditionStatus } from "../../../store/types";
import type { EnginePlayerData } from "../types";

export interface XiTableProps {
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

export interface BenchTableProps {
  players: EnginePlayerData[];
  conditionOf: (playerId: string) => ConditionStatus | undefined;
  numberOf: (playerId: string) => number | null | undefined;
  stagedOnIds: ReadonlySet<string>;
  substitutedOffIds: ReadonlySet<string>;
  canChoose: boolean;
  onChoose: (playerId: string) => void;
}

export function XiTable(_props: XiTableProps) {
  return null;
}

export function BenchTable(_props: BenchTableProps) {
  return null;
}
