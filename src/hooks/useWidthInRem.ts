import { type RefObject, useLayoutEffect, useState } from "react";

/**
 * How many whole rem wide the element is, kept current as it resizes. The rem is the root's, so the
 * UI scale counts as it does in a container query.
 *
 * Null where the browser can't measure (no ResizeObserver: a test's DOM).
 */
export function useWidthInRem(ref: RefObject<HTMLElement | null>): number | null {
  const [width, setWidth] = useState<number | null>(null);

  // A layout effect, so the first frame drawn is already laid out for the width.
  useLayoutEffect(() => {
    const element = ref.current;
    if (!element || typeof ResizeObserver === "undefined") return undefined;
    const measure = () => {
      const rootPx = Number.parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
      setWidth(Math.floor(element.getBoundingClientRect().width / rootPx));
    };
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    measure();
    return () => observer.disconnect();
  }, [ref]);

  return width;
}
