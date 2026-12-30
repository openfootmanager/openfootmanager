/** Tenths that a floating-point product may miss by, so 1.1 points are 11 tenths and not 12. */
const NOISE = 1e-9;

/**
 * The points to reach, to one decimal, for a line the backend has at `line`: rounded up, so a tally
 * just short of the line never reads as having reached it, and never below nothing earned.
 */
export function pointsToReach(line: number): number {
  return Math.max(0, Math.ceil(line * 10 - NOISE) / 10);
}

/**
 * `parts` to one decimal each, still adding up to their own total to one decimal. Rounded apart,
 * they can miss it by a tenth or two; here the tenths left over go to the parts that lost the most
 * by rounding down. A part worth nothing stays nothing.
 */
export function partsToOneDecimal(parts: readonly number[]): number[] {
  const tenths = parts.map((part) => part * 10);
  const kept = tenths.map(Math.floor);
  const total = tenths.reduce((sum, value) => sum + value, 0);
  const left = Math.round(total - kept.reduce((sum, value) => sum + value, 0));
  const lost = (index: number) => tenths[index] - kept[index];
  const raised = new Set(
    kept
      .map((_, index) => index)
      .sort((a, b) => lost(b) - lost(a))
      .slice(0, left),
  );
  return kept.map((value, index) => (raised.has(index) ? value + 1 : value) / 10);
}
