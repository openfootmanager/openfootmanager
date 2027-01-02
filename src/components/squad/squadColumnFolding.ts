import type { PlayerAttribute } from "../../lib/playerAttributes";

/**
 * The widths, in rem, the roster's columns need in the language with the longest words. The number,
 * name, positions, condition, rating and row menu are always there, with the details button.
 */
const ALWAYS_THERE = 44;
const ATTRIBUTE = 3;
/** The columns that give way to the chosen attributes, the first to go first. */
const GIVE_WAY: readonly [key: string, width: number][] = [
  ["traits", 13.5],
  ["contract", 13.5],
  ["morale", 4],
  ["age", 4],
];

/**
 * The columns that move into the row's details in a table `width` rem wide so that the others fit
 * without scrolling sideways: the ones the user did not choose first, then the attributes from the
 * last one back.
 */
export function squadColumnsToFold(
  attributes: readonly PlayerAttribute[],
  width: number,
): ReadonlySet<string> {
  const inOrder: [key: string, width: number][] = [
    ...GIVE_WAY,
    ...[...attributes].reverse().map((key): [string, number] => [key, ATTRIBUTE]),
  ];
  let needed = inOrder.reduce((sum, [, column]) => sum + column, ALWAYS_THERE);
  const folded = new Set<string>();
  for (const [key, column] of inOrder) {
    if (needed <= width) break;
    folded.add(key);
    needed -= column;
  }
  return folded;
}
