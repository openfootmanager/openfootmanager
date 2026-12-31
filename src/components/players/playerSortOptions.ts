import type { PlayerSortKey, PlayersPageQuery } from "../../services/playersService";

/**
 * The fields a player list can be sorted by, as the card views' sort control offers them (the
 * backend sorts the page by `sort_key`). The Players list, the transfer market and the scouting
 * search all page through the same query, so they offer the same fields.
 */
export const PLAYER_SORT_OPTIONS: readonly { key: PlayerSortKey; labelKey: string }[] = [
  { key: "name", labelKey: "common.name" },
  { key: "position", labelKey: "common.position" },
  { key: "age", labelKey: "common.age" },
  { key: "team", labelKey: "common.team" },
  { key: "value", labelKey: "common.value" },
  { key: "ovr", labelKey: "common.ovr" },
];

/**
 * The sort after a press on the header of `key`: that column, a name from A to Z and anything else
 * from the highest, or the other way round when the list is sorted by it already.
 */
export function sortAfterHeaderPress(
  { sort_key, sort_asc }: Pick<PlayersPageQuery, "sort_key" | "sort_asc">,
  key: PlayerSortKey,
): Pick<PlayersPageQuery, "sort_key" | "sort_asc"> {
  return { sort_key: key, sort_asc: sort_key === key ? !sort_asc : key === "name" };
}
