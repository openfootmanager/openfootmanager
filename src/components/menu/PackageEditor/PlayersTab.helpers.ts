import { isIsoDay } from "../../../lib/dateFormatting";
import { baseMoneyToDisplay } from "../../../lib/valueFormatting";
import type { PositionTable } from "../../../lib/positionTable";
import { foldForSearch } from "../../../lib/searchText";
import type { PlayersPageQuery, PositionFilter } from "../../../services/playersService";
import type { PlayerDef } from "./types";

/** The shared list filters the editor offers; the rest of a players query has no meaning here. */
export type EditorPlayerQuery = Pick<
  PlayersPageQuery,
  "search" | "positions" | "age_min" | "age_max" | "ovr_min" | "ovr_max" | "value_min" | "value_max"
>;

/** Whole years between two ISO days. The editor has no running game, so no backend age to show. */
function wholeYears(from: string, to: string): number {
  const years = Number(to.slice(0, 4)) - Number(from.slice(0, 4));
  return to.slice(5) < from.slice(5) ? years - 1 : years;
}

/**
 * The age a date of birth gives on `today`: null when none is written, when it is no real day, or
 * when it is still to come.
 */
export function ageFromBirth(dateOfBirth: string | null | undefined, today: string): number | null {
  if (!dateOfBirth || !isIsoDay(dateOfBirth)) return null;
  const age = wholeYears(dateOfBirth, today);
  return age < 0 ? null : age;
}

/**
 * A player's age as the package writes it, by the generator's rule: a real date of birth wins, and
 * the written age stands in for one that is missing or cannot be read. Null leaves it to the game.
 */
export function authoredAge(player: PlayerDef, today: string): number | null {
  const { dateOfBirth } = player;
  if (dateOfBirth && isIsoDay(dateOfBirth)) return ageFromBirth(dateOfBirth, today);
  return player.age ?? null;
}

function matchesPositions(
  position: string,
  chosen: PositionFilter[],
  positions: PositionTable,
): boolean {
  if (chosen.length === 0) return true;
  return chosen.some((filter) =>
    "exact" in filter ? position === filter.exact : positions.groupOf(position) === filter.group,
  );
}

/** A line's own name ("Defender"), where the line has finer positions the package could have used. */
function isBroadPosition(position: string, positions: PositionTable): boolean {
  return positions.groupOf(position) === position && positions.membersOf(position).length > 1;
}

interface Bounds {
  min: number | null;
  max: number | null;
}

/** How a figure stands against a range; "open" is a figure the package leaves to the game. */
type Fit = "in" | "out" | "open";

function fit(figure: number | null, { min, max }: Bounds): Fit {
  if (figure === null) return "open";
  return (min !== null && figure < min) || (max !== null && figure > max) ? "out" : "in";
}

/**
 * The overall the package gives a player. One written beside an attribute block is not his ability:
 * the generator takes the attributes and never reads it, so for him it counts as not written.
 */
export function authoredOverall(player: PlayerDef): number | null {
  return player.attributes ? null : (player.overall ?? null);
}

/** The written value in the currency the rows show it in, rounded as they round it. */
function shownValue(player: PlayerDef): number | null {
  return player.value === null || player.value === undefined
    ? null
    : baseMoneyToDisplay(player.value);
}

/** The ranges with a bound set, each with the figure it asks about; the others cost nothing. */
function activeRanges(query: EditorPlayerQuery, today: string) {
  const ranges: (Bounds & { figureOf: (player: PlayerDef) => number | null })[] = [
    { figureOf: (player) => authoredAge(player, today), min: query.age_min, max: query.age_max },
    { figureOf: authoredOverall, min: query.ovr_min, max: query.ovr_max },
    { figureOf: shownValue, min: query.value_min, max: query.value_max },
  ];
  return ranges.filter(({ min, max }) => min !== null || max !== null);
}

/** A player paired with its index in the unfiltered array. */
export interface IndexedPlayer {
  player: PlayerDef;
  i: number;
}

export interface FilterPlayerRowsParams {
  players: PlayerDef[];
  /** Omit to include every player; set to scope to the youth or senior list. */
  youthOnly?: boolean;
  /** `value_min` and `value_max` are in the currency the player chose, as the rows show a value. */
  query: EditorPlayerQuery;
  /** Only the players left on a broad position, to find the ones still to be given an exact one. */
  broadOnly?: boolean;
  teamNames: Map<string, string>;
  positions: PositionTable;
  /** Ages are counted on this day. */
  today: string;
}

export interface FilteredPlayerRows {
  /** Everything in scope, before any filter narrows it. */
  scoped: IndexedPlayer[];
  /** What the filters left. */
  filtered: IndexedPlayer[];
  /** How many a range left out only because the game decides the figure it asks about. */
  leftOut: number;
}

function displayName(player: PlayerDef): string {
  return player.name || `${player.firstName} ${player.lastName}`;
}

function matchesSearch(player: PlayerDef, needle: string, teamNames: Map<string, string>) {
  // Club matches on the name the row displays as well as the stored id: searching for what is on
  // screen finding nothing was its own small bug.
  const clubName = player.club ? teamNames.get(player.club) : undefined;
  return [
    displayName(player),
    player.id,
    player.club,
    clubName ?? "",
    player.position,
    player.nationality,
  ].some((text) => foldForSearch(text).includes(needle));
}

/**
 * Narrow the player list, keeping each player's index in the array it came from. That index is the
 * record's identity everywhere else (edit, delete, duplicate and the selection highlight all address
 * the unfiltered array), so it has to survive filtering rather than be recomputed from the result.
 */
export function filterPlayerRows({
  players,
  youthOnly,
  query,
  broadOnly,
  teamNames,
  positions,
  today,
}: FilterPlayerRowsParams): FilteredPlayerRows {
  const needle = foldForSearch((query.search ?? "").trim());
  const ranges = activeRanges(query, today);
  const scoped: IndexedPlayer[] = [];
  const filtered: IndexedPlayer[] = [];
  let leftOut = 0;
  for (let i = 0; i < players.length; i += 1) {
    const player = players[i];
    if (youthOnly !== undefined && Boolean(player.youth) !== youthOnly) continue;
    const row = { player, i };
    scoped.push(row);

    // Position first: one comparison rules a player out where the search needs six.
    if (!matchesPositions(player.position, query.positions, positions)) continue;
    if (broadOnly && !isBroadPosition(player.position, positions)) continue;
    if (needle && !matchesSearch(player, needle, teamNames)) continue;
    const fits = ranges.map((range) => fit(range.figureOf(player), range));
    if (fits.includes("out")) continue;
    if (fits.includes("open")) leftOut += 1;
    else filtered.push(row);
  }
  return { scoped, filtered, leftOut };
}
