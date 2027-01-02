import type { RefObject } from "react";

import { useWidthInRem } from "./useWidthInRem";

/**
 * Whether the element is at least `rem` (a whole number) wide, kept current as it resizes. The rem
 * is the root's, so the UI scale moves the threshold with everything else, as a container query's
 * rem does.
 *
 * True where the browser can't measure (no ResizeObserver: a test's DOM), so a screen that can't
 * tell its width lays out as it does when there is room.
 */
export function useWidthAtLeast(ref: RefObject<HTMLElement | null>, rem: number): boolean {
  const width = useWidthInRem(ref);
  return width === null || width >= rem;
}
