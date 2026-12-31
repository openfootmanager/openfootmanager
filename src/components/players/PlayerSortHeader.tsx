import type { PlayerSortKey } from "../../services/playersService";
import { SortHeaderButton } from "../ui";

/** A column header that sorts a list of players, for every table that pages through them. */
export default function PlayerSortHeader({
  label,
  sortKey,
  current,
  asc,
  onClick,
  className = "px-4 py-3",
}: {
  label: string;
  sortKey: PlayerSortKey;
  current: PlayerSortKey;
  asc: boolean;
  onClick: (k: PlayerSortKey) => void;
  /** The cell's padding, that of the table's other cells. */
  className?: string;
}) {
  const direction = current === sortKey ? (asc ? "asc" : "desc") : null;
  return (
    <th
      scope="col"
      aria-sort={direction ? (direction === "asc" ? "ascending" : "descending") : undefined}
      className={`text-left text-caption ${
        direction ? "font-semibold text-fg" : "font-medium text-fg-subtle"
      }`}
    >
      <SortHeaderButton
        header={label}
        direction={direction}
        onSort={() => onClick(sortKey)}
        className={className}
      />
    </th>
  );
}
