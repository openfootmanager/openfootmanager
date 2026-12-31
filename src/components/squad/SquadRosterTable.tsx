import { type ComponentProps, useRef } from "react";

import { useWidthInRem } from "../../hooks/useWidthInRem";
import type { PlayerData } from "../../store/gameStore";
import { DataTable } from "../ui";
import { squadColumnsToFold } from "./squadColumnFolding";
import type { SquadListSortKey } from "./SquadRosterView.state";
import { SquadSortControl, type SquadSortControlProps } from "./SquadSortControl";

type SquadRosterTableProps = SquadSortControlProps &
  Omit<ComponentProps<typeof DataTable<PlayerData>>, "sort" | "onSortChange">;

/**
 * The roster's table. With attributes chosen it keeps the columns that fit its width and moves the
 * rest into the rows' details; a column that moved has no header to press, so the sort control the
 * cards use then stands above the table if the list can be sorted by it.
 */
export function SquadRosterTable({
  attributes,
  sortKey,
  sortDir,
  onSort,
  columns,
  ...table
}: SquadRosterTableProps) {
  const box = useRef<HTMLDivElement>(null);
  const width = useWidthInRem(box);
  const folded =
    width !== null && attributes.length > 0 ? squadColumnsToFold(attributes, width) : null;
  return (
    <div ref={box}>
      {folded && columns.some(({ key, sortable }) => sortable && folded.has(key)) ? (
        <div className="flex justify-end px-4 pt-3">
          <SquadSortControl {...{ attributes, sortKey, sortDir, onSort }} />
        </div>
      ) : null}
      <DataTable
        {...table}
        columns={
          folded
            ? columns.map((column) => ({
                ...column,
                drawer: folded.has(column.key) ? ("always" as const) : false,
              }))
            : columns
        }
        sort={{ key: sortKey, direction: sortDir }}
        onSortChange={(key) => onSort(key as SquadListSortKey)}
      />
    </div>
  );
}
