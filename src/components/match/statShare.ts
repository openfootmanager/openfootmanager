/**
 * The home side's share of a stat's bar, in percent. Null when neither side has any: a bar in
 * either colour would claim all of nothing. Possession arrives as a share already (`homePct`).
 */
export function homeShare(
  home: number | string,
  away: number | string,
  homePct?: number,
): number | null {
  if (homePct !== undefined) return homePct;
  const hv = typeof home === "number" ? home : 0;
  const av = typeof away === "number" ? away : 0;
  return hv + av === 0 ? null : (hv / (hv + av)) * 100;
}
