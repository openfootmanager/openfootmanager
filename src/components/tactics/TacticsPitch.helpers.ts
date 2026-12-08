import type { CSSProperties } from "react";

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

/** How far a token reaches from its centre, each way, in rem: half its width, half its height. */
export interface TokenReach {
  x: number;
  y: number;
}

/**
 * The reach of the shared `PitchToken` in the 6rem box the Tactics and pre-match pitches draw it
 * in: half its width with its focus ring, and half its height with the badges that stand above it.
 */
export const PITCH_TOKEN_REACH: TokenReach = { x: 3.25, y: 3 };

/**
 * The style that draws a token's centre at `point` of the drawing, held the token's `reach` inside
 * every edge: a slot stood on a goal line or a touchline is drawn as near it as the whole token
 * fits, not half outside the pitch and cut off. Only the picture is held back. The spot keeps the
 * whole pitch, and the point is carried as it is in `--token-x` and `--token-y`, beside the reach
 * in `--token-reach-x` and `--token-reach-y`.
 */
export function tokenPlaceStyle(point: PitchPoint, reach: TokenReach): CSSProperties {
  return {
    "--token-x": `${point.x}%`,
    "--token-y": `${point.y}%`,
    "--token-reach-x": `${reach.x}rem`,
    "--token-reach-y": `${reach.y}rem`,
    left: "clamp(var(--token-reach-x), var(--token-x), calc(100% - var(--token-reach-x)))",
    top: "clamp(var(--token-reach-y), var(--token-y), calc(100% - var(--token-reach-y)))",
  } as CSSProperties;
}

/**
 * Where a token whose place is `point` is really drawn in a drawing of `box`, on a screen whose rem
 * is `remPixels`: `tokenPlaceStyle`'s hold inside the edges, worked out in percent of the box. For
 * reading a drop against the token the manager sees, not against a spot it is no longer drawn at.
 */
export function drawnPoint(
  point: PitchPoint,
  reach: TokenReach,
  box: PitchBox,
  remPixels: number,
): PitchPoint {
  const held = (percent: number, reachRem: number, size: number): number => {
    if (size <= 0) return percent;
    // A token wider than the drawing is drawn at its middle, as `clamp()` resolves it.
    const inside = Math.min(((reachRem * remPixels) / size) * PITCH_END, PITCH_END / 2);
    return Math.min(PITCH_END - inside, Math.max(inside, percent));
  };
  return {
    x: held(point.x, reach.x, box.width),
    y: held(point.y, reach.y, box.height),
  };
}
