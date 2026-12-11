import { formatDate } from "../../lib/helpers";

export interface SaveProgressDates {
  /** In-game dates from the save's index; absent on older entries and unreadable saves. */
  game_date?: string | null;
  start_date?: string | null;
}

const DAY_MS = 24 * 60 * 60 * 1000;

type SaveProgressFormat = (key: string, options: { date: string; day: number }) => string;

/**
 * How far along a career is in-game, from its index dates: the formatted in-game date and the
 * days elapsed since the career started. Null when either date is missing or unparseable, or
 * the career day is negative, so the row simply shows no progress line (#1561).
 */
export function saveProgress(
  save: SaveProgressDates,
  language: string,
  format: SaveProgressFormat,
): string | null {
  if (!save.game_date || !save.start_date) return null;
  const gameMs = Date.parse(save.game_date);
  const startMs = Date.parse(save.start_date);
  if (Number.isNaN(gameMs) || Number.isNaN(startMs)) return null;
  const day = Math.round((gameMs - startMs) / DAY_MS);
  if (day < 0) return null;
  return format("menu.saveProgress", {
    date: formatDate(save.game_date, language),
    day,
  });
}
