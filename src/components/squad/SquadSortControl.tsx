import { useTranslation } from "react-i18next";

import type { PlayerAttribute } from "../../lib/playerAttributes";
import { SortControl } from "../ui";
import type { SquadListSortKey, SquadListSortState } from "./SquadRosterView.state";

/** The roster table's own sortable columns, named as its headers are. */
const SQUAD_SORT_OPTIONS: readonly { key: SquadListSortKey; labelKey: string }[] = [
  { key: "jersey", labelKey: "squad.jerseyNumberFull" },
  { key: "name", labelKey: "common.name" },
  { key: "pos", labelKey: "squad.pos" },
  { key: "age", labelKey: "common.age" },
  { key: "condition", labelKey: "common.condition" },
  { key: "morale", labelKey: "common.morale" },
  { key: "ovr", labelKey: "common.ovr" },
  { key: "contract", labelKey: "common.contract" },
];

export interface SquadSortControlProps {
  /** The attributes the user chose as columns, which the roster sorts by too. */
  attributes: readonly PlayerAttribute[];
  sortKey: SquadListSortState["sortKey"];
  sortDir: SquadListSortState["sortDir"];
  /** The table header's toggle: a new field starts in its own direction, the same one flips. */
  onSort: (key: SquadListSortKey) => void;
}

/** The roster's sort where a header can't be pressed: on the cards, and for a folded column. */
export function SquadSortControl({ attributes, sortKey, sortDir, onSort }: SquadSortControlProps) {
  const { t } = useTranslation();
  const ascending = sortDir === "asc";
  return (
    <SortControl
      options={[
        ...SQUAD_SORT_OPTIONS,
        ...attributes.map((key) => ({ key, labelKey: `common.attributes.${key}` })),
      ].map(({ key, labelKey }) => ({ key, label: t(labelKey) }))}
      sortKey={sortKey}
      ascending={ascending}
      onChange={(key, nextAscending) => {
        // The header's toggle owns each field's starting direction. Picking the field already
        // chosen again leaves the sort as it is, where a header click would flip it.
        if (key !== sortKey || nextAscending !== ascending) onSort(key);
      }}
    />
  );
}
