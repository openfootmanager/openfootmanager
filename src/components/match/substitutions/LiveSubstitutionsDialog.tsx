// The substitutions dialog of a live match: the dialog itself, fed with the backend's condition
// bands. Kept apart so the bands are read only while the dialog is open.
import type { MatchSnapshot } from "../types";
import { SubstitutionsDialog, type SubstitutionsDialogProps } from "./SubstitutionsDialog";
import { useLivePlayerStatus } from "./useLivePlayerStatus";

type Props = Omit<SubstitutionsDialogProps, "conditionOf" | "numberOf"> & {
  snapshot: MatchSnapshot;
  /** Shirt numbers by player id. */
  jerseyNumbers: ReadonlyMap<string, number>;
};

export function LiveSubstitutionsDialog({ jerseyNumbers, ...dialog }: Props) {
  const { snapshot, side } = dialog;
  const subsMade = side === "Home" ? snapshot.home_subs_made : snapshot.away_subs_made;
  const conditionOf = useLivePlayerStatus(`${snapshot.current_minute}:${subsMade}`);
  return (
    <SubstitutionsDialog
      {...dialog}
      conditionOf={conditionOf}
      numberOf={(playerId) => jerseyNumbers.get(playerId) ?? null}
    />
  );
}
