import { useCallback, useRef } from "react";

import type { ShowMissedDays } from "./MissedDaysBar";

/**
 * Holds how far the days have got for a bar that can leave the page while they are played. `connect`
 * is the bar's `ref`: a bar that comes back is told at once.
 */
export function useMissedDaysBar() {
  const bar = useRef<ShowMissedDays | null>(null);
  const progress = useRef<Parameters<ShowMissedDays>[0]>(null);
  const show = useCallback<ShowMissedDays>((next) => {
    progress.current = next;
    bar.current?.(next);
  }, []);
  const connect = useCallback((next: ShowMissedDays | null) => {
    bar.current = next;
    next?.(progress.current);
  }, []);
  return { show, connect };
}
