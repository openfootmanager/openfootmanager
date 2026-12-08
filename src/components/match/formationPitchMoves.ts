import type { PitchSpot } from "../../store/generated/PitchSpot";
import { spotOfPoint, type PitchPoint } from "../tactics/TacticsPitch.helpers";

/** What a player's token was let go as: on a teammate, or somewhere on the pitch. */
export type PlayerMove =
  | { kind: "swap"; withPlayerId: string }
  | { kind: "place"; spot: PitchSpot };

/** What the match made of a move: nothing to say when it took it, or why it refused it. */
export type PlayerMoveAnswer = undefined | { refused: string };

/**
 * What a screen does with a move made on its pitch: it sends it to the match. A screen that waits
 * for the match's answer says so with the promise, which is settled once the answer is drawn from,
 * and answers a refusal with its reason in the player's language, for the pitch to show.
 */
export type PlayerMoveHandler = (
  playerId: string,
  move: PlayerMove,
) => PlayerMoveAnswer | Promise<PlayerMoveAnswer>;

/** A player's token where the pitch draws it, in percent of the drawing. */
export interface DrawnToken {
  id: string;
  x: number;
  y: number;
  isGoalkeeper: boolean;
  /** Lined up to come off: shown unavailable, so neither moved nor swapped with. */
  isComingOff?: boolean;
}

/**
 * How near a teammate's token a drop must land to be a swap with him, in percent of the drawing's
 * width and of its height: about the size a token is drawn at.
 */
const SWAP_REACH = { x: 8, y: 6 };

/**
 * What letting `draggedId`'s token go at `point` means: a swap with the teammate whose token it
 * landed on (the nearest, when two are within reach), else standing him at that spot. No move for
 * the goalkeeper let go on open pitch: he stands in goal. No move either when the token it landed
 * on is a teammate's who is coming off: he is not swapped with, and nobody is stood on top of him.
 */
export function moveForDrop(
  draggedId: string,
  point: PitchPoint,
  tokens: readonly DrawnToken[],
): PlayerMove | null {
  let nearest: { token: DrawnToken; reach: number } | null = null;
  for (const token of tokens) {
    if (token.id === draggedId) continue;
    const reach = Math.hypot(
      (point.x - token.x) / SWAP_REACH.x,
      (point.y - token.y) / SWAP_REACH.y,
    );
    if (reach <= 1 && (nearest === null || reach < nearest.reach)) nearest = { token, reach };
  }
  if (nearest?.token.isComingOff) return null;
  if (nearest) return { kind: "swap", withPlayerId: nearest.token.id };
  const dragged = tokens.find((token) => token.id === draggedId);
  if (dragged?.isGoalkeeper) return null;
  return { kind: "place", spot: spotOfPoint(point) };
}
