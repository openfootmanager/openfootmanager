import { useEffect, useRef, useState, type PointerEvent } from "react";

import type { PitchSpot } from "../../store/generated/PitchSpot";

import {
  nudgedSpot,
  pointOfSpot,
  spotAtPointer,
  spotOfPoint,
  type PitchPoint,
} from "../tactics/TacticsPitch.helpers";
import {
  moveForDrop,
  type DrawnToken,
  type PlayerMove,
  type PlayerMoveHandler,
} from "./formationPitchMoves";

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

/** Where the last move sent a token, and whether the match has answered that move. */
interface SentTo {
  spot: PitchSpot;
  answered: boolean;
}

/**
 * Moving the tokens of the match pitch: a token is dragged onto a teammate (the two swap) or onto
 * open pitch (he stands there), or moved two points with Alt and an arrow key. The pitch only
 * reports the move (`onPlayerMove`); the screen sends it to the match, whose answer draws it. With
 * no `onPlayerMove` nothing can be moved.
 */
export function useFormationPitchDrag(
  tokens: readonly DrawnToken[],
  onPlayerMove?: PlayerMoveHandler,
) {
  const pitch = useRef<HTMLDivElement>(null);
  // The press under way. A ref: a drag's last move and its release can land in one frame.
  const press = useRef<Press | null>(null);
  // A drag that ends on the token it started on is followed by a click, which is not a pick.
  const endedADrag = useRef(false);
  const [carried, setCarried] = useState<{ id: string; point: PitchPoint } | null>(null);
  // A token is drawn where the match's last answer has it, so a key pressed before the answer to the
  // move before (a key press, a drag or a swap) would start from the same place: two presses would
  // send the same spot twice, and one after a drag would undo the drag. Each press starts from
  // where the last move sent the token instead, until that move has been answered and drawn.
  const sentTo = useRef(new Map<string, SentTo>());
  const [, drawAfterAnswer] = useState(0);
  useEffect(() => {
    // After every draw: an answered move is in the tokens now, or was refused and is not coming.
    for (const [id, sent] of sentTo.current) {
      if (sent.answered) sentTo.current.delete(id);
    }
  });

  /** Where `token` stands once every move sent for it has been answered. */
  const standsAt = (token: DrawnToken): PitchSpot =>
    sentTo.current.get(token.id)?.spot ?? spotOfPoint({ x: token.x, y: token.y });

  /** Reports `move` to the screen, and remembers where it sends its tokens until it is answered. */
  const send = (token: DrawnToken, move: PlayerMove): void => {
    if (!onPlayerMove) return;
    const sent: SentTo[] = [];
    const remember = (id: string, spot: PitchSpot) => {
      const record = { spot, answered: false };
      sent.push(record);
      sentTo.current.set(id, record);
    };
    if (move.kind === "place") {
      remember(token.id, move.spot);
    } else {
      // The two take each other's places.
      const other = tokens.find((candidate) => candidate.id === move.withPlayerId);
      const [mine, theirs] = [standsAt(token), other ? standsAt(other) : null];
      if (other && theirs) {
        remember(token.id, theirs);
        remember(other.id, mine);
      }
    }
    const answered = () => {
      for (const record of sent) record.answered = true;
      // A refused move changes no token, so nothing else would draw again and forget it.
      drawAfterAnswer((draws) => draws + 1);
    };
    // Answered either way: a screen whose send fails has still had its answer.
    void Promise.resolve(onPlayerMove(token.id, move)).then(answered, answered);
  };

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
    // Another finger's release is not this press's: the drag stays with the pointer that began it.
    if (!pressed || pressed.id !== token.id || pressed.pointerId !== event.pointerId) return;
    press.current = null;
    if (!pressed.travelled) return;
    endedADrag.current = true;
    const point = pointUnder(event) ?? carried?.point ?? null;
    setCarried(null);
    const move = point ? moveForDrop(token.id, point, tokens) : null;
    if (move) send(token, move);
  };

  /** The pointer handlers a token needs to be dragged; none when the pitch cannot be moved on. */
  const tokenDragProps = (token: DrawnToken) => {
    if (!onPlayerMove || token.isComingOff) return {};
    return {
      onPointerDown: (event: PointerEvent<HTMLElement>) => {
        // A second finger while a token is carried: that drag is the first finger's to finish.
        const held = press.current;
        if (held?.travelled && held.pointerId !== event.pointerId) return;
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
      onPointerCancel: (event: PointerEvent<HTMLElement>) => {
        if (press.current?.pointerId !== event.pointerId) return;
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

  /**
   * Moves `token` two points for an arrow `key`; whether it did. The goalkeeper never moves, nor
   * does a player who is coming off.
   */
  const moveByKey = (token: DrawnToken, key: string): boolean => {
    if (!onPlayerMove || token.isGoalkeeper || token.isComingOff) return false;
    const spot = nudgedSpot(standsAt(token), key);
    if (!spot) return false;
    send(token, { kind: "place", spot });
    return true;
  };

  /** Where `token` is drawn now: under the pointer while it is carried, else where it stands. */
  const pointOf = (token: DrawnToken): PitchPoint =>
    carried?.id === token.id ? carried.point : { x: token.x, y: token.y };

  return { pitch, pointOf, tokenDragProps, isEndOfDrag, moveByKey };
}
