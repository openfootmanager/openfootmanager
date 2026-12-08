// The substitutions dialog: the pitch, the two tables and the tray.
//
// This file is a scaffold for the red tests: it draws nothing yet.
import type { ConditionStatus } from "../../../store/types";
import type { MatchSnapshot } from "../types";

export interface SubstitutionsDialogProps {
  snapshot: MatchSnapshot;
  side: "Home" | "Away";
  conditionOf: (playerId: string) => ConditionStatus | undefined;
  numberOf: (playerId: string) => number | null | undefined;
  onSnapshot: (snapshot: MatchSnapshot) => void;
  onFormationChange: (formation: string) => void;
  onPlayStyleChange: (playStyle: string) => void;
  onClose: () => void;
}

export function SubstitutionsDialog(_props: SubstitutionsDialogProps) {
  return null;
}
