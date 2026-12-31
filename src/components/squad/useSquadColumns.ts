import { useMemo, useState } from "react";

import { knownAttributes, type PlayerAttribute } from "../../lib/playerAttributes";
import { useSettingsStore } from "../../store/settingsStore";
import {
  DEFAULT_SQUAD_LIST_SORT_STATE,
  nextSquadSort,
  sortByShownColumns,
  type SquadListSortKey,
  type SquadListSortState,
} from "./SquadRosterView.state";

export function useSquadColumns(
  sortState?: SquadListSortState,
  onSortStateChange?: (sort: SquadListSortState) => void,
) {
  const names = useSettingsStore((state) => state.settings.squad_attribute_columns);
  const updateSettings = useSettingsStore((state) => state.updateSettings);
  const attributeColumns = useMemo(() => knownAttributes(names ?? []), [names]);
  const [localSort, setLocalSort] = useState(DEFAULT_SQUAD_LIST_SORT_STATE);
  const heldSort = sortState ?? localSort;
  const updateSort = onSortStateChange ?? setLocalSort;
  const activeSort = useMemo(
    () => sortByShownColumns(heldSort, attributeColumns),
    [heldSort, attributeColumns],
  );

  const chooseColumns = (chosen: PlayerAttribute[]) => {
    void updateSettings({ squad_attribute_columns: chosen });
    // Dropping a column also drops its sort, even if the manager later adds it back.
    if (attributeColumns.some((shown) => !chosen.includes(shown))) {
      updateSort(sortByShownColumns(heldSort, chosen));
    }
  };

  const toggleSort = (key: SquadListSortKey) => updateSort(nextSquadSort(activeSort, key));
  return { attributeColumns, chooseColumns, activeSort, toggleSort };
}
