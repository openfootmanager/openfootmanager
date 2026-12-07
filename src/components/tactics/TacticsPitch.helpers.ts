import type { PitchSpot } from "../../store/generated/PitchSpot";

/** A point of the pitch drawing, in percent of its box: `x` from the left edge, `y` from the top. */
export interface PitchPoint {
  x: number;
  y: number;
}

/** The screen box of the pitch drawing: what `getBoundingClientRect` answers for it. */
export interface PitchBox {
  left: number;
  top: number;
  width: number;
  height: number;
}

/** The far end of the pitch, and its far touchline, in a spot's percent. */
const PITCH_END = 100;
/** How far one press of an arrow key carries a lifted slot, in percent of the pitch. */
const NUDGE_STEP = 2;

function onThePitch(percent: number): number {
  return Math.min(PITCH_END, Math.max(0, Math.round(percent)));
}

/** Where the drawing shows `spot`. */
export function pointOfSpot(spot: PitchSpot): PitchPoint {
  // The team attacks up the screen: its own goal line, depth 0, is the bottom edge.
  return { x: spot.lateral, y: PITCH_END - spot.depth };
}

/** The spot the drawing's `point` stands for, in the whole percent the backend stores. */
export function spotOfPoint(point: PitchPoint): PitchSpot {
  return { depth: onThePitch(PITCH_END - point.y), lateral: onThePitch(point.x) };
}

/** The spot under a pointer at (`clientX`, `clientY`), or none while the drawing has no size. */
export function spotAtPointer(box: PitchBox, clientX: number, clientY: number): PitchSpot | null {
  if (box.width <= 0 || box.height <= 0) return null;
  return spotOfPoint({
    x: ((clientX - box.left) / box.width) * PITCH_END,
    y: ((clientY - box.top) / box.height) * PITCH_END,
  });
}

/** The spot one press of `key` carries `spot` to, or none when `key` is not an arrow. */
export function nudgedSpot(spot: PitchSpot, key: string): PitchSpot | null {
  switch (key) {
    case "ArrowUp":
      return { ...spot, depth: onThePitch(spot.depth + NUDGE_STEP) };
    case "ArrowDown":
      return { ...spot, depth: onThePitch(spot.depth - NUDGE_STEP) };
    case "ArrowLeft":
      return { ...spot, lateral: onThePitch(spot.lateral - NUDGE_STEP) };
    case "ArrowRight":
      return { ...spot, lateral: onThePitch(spot.lateral + NUDGE_STEP) };
    default:
      return null;
  }
}
