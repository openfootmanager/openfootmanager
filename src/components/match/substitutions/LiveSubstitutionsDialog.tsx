// The substitutions dialog of a live match: the dialog itself, fed with the backend's condition
// bands and morale. Kept apart so they are read only while the dialog is open.
import type { MatchSnapshot } from "../types";
import { SubstitutionsDialog, type SubstitutionsDialogProps } from "./SubstitutionsDialog";
import { useLivePlayerStatus } from "./useLivePlayerStatus";

type Props = Omit<
  SubstitutionsDialogProps,
  "conditionOf" | "moraleOf" | "numberOf" | "revision"
> & {
  snapshot: MatchSnapshot;
  /** Shirt numbers by player id. */
  jerseyNumbers: ReadonlyMap<string, number>;
};

export function LiveSubstitutionsDialog({ jerseyNumbers, ...dialog }: Props) {
  const { snapshot, side } = dialog;
  const home = side === "Home";
  // Everything the figures depend on: the minute, the substitutions made and the formation.
  const revision = [
    snapshot.current_minute,
    home ? snapshot.home_subs_made : snapshot.away_subs_made,
    (home ? snapshot.home_team : snapshot.away_team).formation,
  ].join(":");
  const { conditionOf, moraleOf } = useLivePlayerStatus(revision);
  return (
    <SubstitutionsDialog
      {...dialog}
      revision={revision}
      conditionOf={conditionOf}
      moraleOf={moraleOf}
      numberOf={(playerId) => jerseyNumbers.get(playerId) ?? null}
    />
  );
}
