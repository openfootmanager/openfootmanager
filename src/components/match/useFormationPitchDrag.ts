import { useRef, useState, type PointerEvent } from "react";

import {
  nudgedSpot,
  pointOfSpot,
  spotAtPointer,
  spotOfPoint,
  type PitchPoint,
} from "../tactics/TacticsPitch.helpers";
import { moveForDrop, type DrawnToken, type PlayerMove } from "./formationPitchMoves";

/** How far a press must travel, in screen pixels, before it is a drag and not a click. */
const DRAG_THRESHOLD_PX = 4;

/** The controls a rich token may hold (the pre-match role select): a press on one is its own. */
const TOKEN_CONTROLS = "select, input, textarea, button, [role='combobox'], [role='listbox']";

interface Press {
  id: string;
  pointerId: number;
  x: number;
  y: number;
  travelled: boolean;
}

/**
 * Moving the tokens of the match pitch: a token is dragged onto a teammate (the two swap) or onto
 * open pitch (he stands there), or moved two points with Alt and an arrow key. The pitch only
 * reports the move (`onPlayerMove`); the screen sends it to the match, whose answer draws it. With
 * no `onPlayerMove` nothing can be moved.
 */
export function useFormationPitchDrag(
  tokens: readonly DrawnToken[],
  onPlayerMove?: (playerId: string, move: PlayerMove) => void,
) {
  const pitch = useRef<HTMLDivElement>(null);
  // The press under way. A ref: a drag's last move and its release can land in one frame.
  const press = useRef<Press | null>(null);
  // A drag that ends on the token it started on is followed by a click, which is not a pick.
  const endedADrag = useRef(false);
  const [carried, setCarried] = useState<{ id: string; point: PitchPoint } | null>(null);

  const pointUnder = (event: PointerEvent<HTMLElement>): PitchPoint | null => {
    const box = pitch.current?.getBoundingClientRect();
    const spot = box ? spotAtPointer(box, event.clientX, event.clientY) : null;
    return spot ? pointOfSpot(spot) : null;
  };

  const startsOnAControl = (event: PointerEvent<HTMLElement>): boolean => {
    const control = (event.target as Element).closest(TOKEN_CONTROLS);
    return control !== null && control !== event.currentTarget;
  };

  const handlePointerMove = (token: DrawnToken, event: PointerEvent<HTMLElement>): void => {
    const pressed = press.current;
    if (!pressed || pressed.id !== token.id || pressed.pointerId !== event.pointerId) return;
    const distance = Math.hypot(event.clientX - pressed.x, event.clientY - pressed.y);
    if (!pressed.travelled && distance < DRAG_THRESHOLD_PX) return;
    pressed.travelled = true;
    const point = pointUnder(event);
    if (point) setCarried({ id: token.id, point });
  };

  const handlePointerUp = (token: DrawnToken, event: PointerEvent<HTMLElement>): void => {
    const pressed = press.current;
    press.current = null;
    if (!pressed || pressed.id !== token.id || !pressed.travelled) return;
    endedADrag.current = true;
    const point = pointUnder(event) ?? carried?.point ?? null;
    setCarried(null);
    const move = point ? moveForDrop(token.id, point, tokens) : null;
    if (move) onPlayerMove?.(token.id, move);
  };

  /** The pointer handlers a token needs to be dragged; none when the pitch cannot be moved on. */
  const tokenDragProps = (token: DrawnToken) => {
    if (!onPlayerMove) return {};
    return {
      onPointerDown: (event: PointerEvent<HTMLElement>) => {
        endedADrag.current = false;
        if (event.button !== 0 || startsOnAControl(event)) return;
        press.current = {
          id: token.id,
          pointerId: event.pointerId,
          x: event.clientX,
          y: event.clientY,
          travelled: false,
        };
        // The drag goes on when the pointer leaves the token; a webview without capture still
        // gets the moves made over the token itself.
        event.currentTarget.setPointerCapture?.(event.pointerId);
      },
      onPointerMove: (event: PointerEvent<HTMLElement>) => handlePointerMove(token, event),
      onPointerUp: (event: PointerEvent<HTMLElement>) => handlePointerUp(token, event),
      onPointerCancel: () => {
        press.current = null;
        setCarried(null);
      },
    };
  };

  /** Whether the click now arriving is the end of a drag, to be ignored. Asked once per click. */
  const isEndOfDrag = (): boolean => {
    const ended = endedADrag.current;
    endedADrag.current = false;
    return ended;
  };

  /** Moves `token` two points for an arrow `key`; whether it did (the goalkeeper never moves). */
  const moveByKey = (token: DrawnToken, key: string): boolean => {
    if (!onPlayerMove || token.isGoalkeeper) return false;
    const spot = nudgedSpot(spotOfPoint({ x: token.x, y: token.y }), key);
    if (!spot) return false;
    onPlayerMove(token.id, { kind: "place", spot });
    return true;
  };

  /** Where `token` is drawn now: under the pointer while it is carried, else where it stands. */
  const pointOf = (token: DrawnToken): PitchPoint =>
    carried?.id === token.id ? carried.point : { x: token.x, y: token.y };

  return { pitch, pointOf, tokenDragProps, isEndOfDrag, moveByKey };
}
