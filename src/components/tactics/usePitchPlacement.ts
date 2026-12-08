import { useRef, useState, type KeyboardEvent, type PointerEvent, type RefObject } from "react";

import type { PitchSpot } from "../../store/generated/PitchSpot";
import {
  nudgedSpot,
  pointOfSpot,
  spotAtPointer,
  spotOfPoint,
  type PitchPoint,
} from "./TacticsPitch.helpers";
import type { TacticsPitchSlot } from "./TacticsTab.helpers";

/** How far a press must travel, in screen pixels, before it is a drag and not a click. */
const DRAG_THRESHOLD_PX = 4;

/** What happened to a slot, for the screen to say to a screen reader. */
export type PlacementStep = "lifted" | "dropped" | "putBack";

/** A slot off its place: dragged by the pointer, or lifted and carried with the keys. */
interface Carried {
  slotIndex: number;
  spot: PitchSpot;
  by: "pointer" | "keys";
}

interface Press {
  slotIndex: number;
  pointerId: number;
  x: number;
  y: number;
  travelled: boolean;
}

/** A dropped slot whose save has not been answered: where it was dropped, and by which drop. */
interface UnansweredDrop {
  spot: PitchSpot;
  drop: number;
}

interface UsePitchPlacementArgs {
  /** The drawing, whose box turns a pointer's place on the screen into a spot on the pitch. */
  drawing: RefObject<HTMLElement | null>;
  /** Saves a slot's spot; false when it was not saved, so the slot goes back where it was. */
  onPlaceSlot: (slotIndex: number, spot: PitchSpot) => Promise<boolean>;
  announce: (step: PlacementStep, slot: TacticsPitchSlot) => void;
}

function sameSpot(left: PitchSpot, right: PitchSpot): boolean {
  return left.depth === right.depth && left.lateral === right.lateral;
}

/** Where a slot stands now: at the manager's spot, or where the formation draws it. */
function spotOfSlot(slot: TacticsPitchSlot): PitchSpot {
  return slot.spot ?? spotOfPoint({ x: slot.x, y: slot.y });
}

/**
 * Standing a slot somewhere on the pitch, by drag or by keyboard: which slot is off its place and
 * where it is now, and the one save when it is dropped. A token is dragged with the pointer, or
 * lifted with Space or Enter, carried with the arrow keys and dropped with Space or Enter; Escape
 * puts it back. Nothing is saved until the drop, and a drop where the slot already stood saves
 * nothing. While a save is out the slot stands where it was dropped: it is drawn there, lifted
 * from there, and a drop anywhere else is saved after it, so the last drop is what stands.
 */
export function usePitchPlacement({ drawing, onPlaceSlot, announce }: UsePitchPlacementArgs) {
  const [carried, setCarried] = useState<Carried | null>(null);
  // A dropped slot stays where it was dropped while its save is out; the game then draws it there,
  // or back where it was if the save was refused. One per slot, each ended by its own save only:
  // saves are answered one at a time, and another slot's answer, or an earlier one of this slot,
  // must not take a later drop off the pitch.
  const [unanswered, setUnanswered] = useState<ReadonlyMap<number, UnansweredDrop>>(new Map());
  const drops = useRef(0);
  // The press under way. A ref: a drag's last move and its release can land in one frame, before
  // the state a render would read has caught up.
  const press = useRef<Press | null>(null);

  const spotUnder = (event: PointerEvent<HTMLElement>): PitchSpot | null => {
    const box = drawing.current?.getBoundingClientRect();
    return box ? spotAtPointer(box, event.clientX, event.clientY) : null;
  };

  /** Where `slot` stands once every save asked for it has been answered. */
  const standsAt = (slot: TacticsPitchSlot): PitchSpot =>
    unanswered.get(slot.index)?.spot ?? spotOfSlot(slot);

  const drop = async (slot: TacticsPitchSlot, spot: PitchSpot): Promise<void> => {
    setCarried(null);
    if (sameSpot(spot, standsAt(slot))) return;
    drops.current += 1;
    const thisDrop = drops.current;
    setUnanswered((out) => new Map(out).set(slot.index, { spot, drop: thisDrop }));
    const saved = await onPlaceSlot(slot.index, spot);
    setUnanswered((out) => {
      if (out.get(slot.index)?.drop !== thisDrop) return out;
      const rest = new Map(out);
      rest.delete(slot.index);
      return rest;
    });
    if (saved) announce("dropped", slot);
  };

  const isLiftedByKeys = (slot: TacticsPitchSlot): boolean =>
    carried?.by === "keys" && carried.slotIndex === slot.index;

  /** Where the drawing shows `slot` now: carried, dropped and awaiting its save, or at rest. */
  const pointOf = (slot: TacticsPitchSlot): PitchPoint => {
    if (carried?.slotIndex === slot.index) return pointOfSpot(carried.spot);
    const dropped = unanswered.get(slot.index);
    if (dropped) return pointOfSpot(dropped.spot);
    return { x: slot.x, y: slot.y };
  };

  const handleKeyDown = (slot: TacticsPitchSlot, event: KeyboardEvent<HTMLElement>): void => {
    const lifted = carried && isLiftedByKeys(slot) ? carried : null;
    if (event.key === " " || event.key === "Enter") {
      event.preventDefault();
      if (lifted) {
        void drop(slot, lifted.spot);
      } else {
        setCarried({ slotIndex: slot.index, spot: standsAt(slot), by: "keys" });
        announce("lifted", slot);
      }
      return;
    }
    if (!lifted) return;
    if (event.key === "Escape") {
      event.preventDefault();
      setCarried(null);
      announce("putBack", slot);
      return;
    }
    const next = nudgedSpot(lifted.spot, event.key);
    if (next) {
      event.preventDefault();
      setCarried({ ...lifted, spot: next });
    }
  };

  const handlePointerMove = (slot: TacticsPitchSlot, event: PointerEvent<HTMLElement>): void => {
    const pressed = press.current;
    if (!pressed || pressed.slotIndex !== slot.index || pressed.pointerId !== event.pointerId) {
      return;
    }
    const distance = Math.hypot(event.clientX - pressed.x, event.clientY - pressed.y);
    if (!pressed.travelled && distance < DRAG_THRESHOLD_PX) return;
    pressed.travelled = true;
    const spot = spotUnder(event);
    if (spot) setCarried({ slotIndex: slot.index, spot, by: "pointer" });
  };

  const handlePointerUp = (slot: TacticsPitchSlot, event: PointerEvent<HTMLElement>): void => {
    const pressed = press.current;
    // Another finger's release is not this press's: the drag stays with the pointer that began it.
    if (!pressed || pressed.slotIndex !== slot.index || pressed.pointerId !== event.pointerId) {
      return;
    }
    press.current = null;
    if (!pressed.travelled) return;
    const spot = spotUnder(event) ?? carried?.spot ?? null;
    if (spot) void drop(slot, spot);
    else setCarried(null);
  };

  /** The handlers and state a slot's token needs to be dragged or carried. */
  const tokenProps = (slot: TacticsPitchSlot) => ({
    "aria-pressed": isLiftedByKeys(slot),
    onKeyDown: (event: KeyboardEvent<HTMLElement>) => handleKeyDown(slot, event),
    // A lifted player whose token loses the focus is put back: the keys can no longer reach him.
    onBlur: () => {
      if (isLiftedByKeys(slot)) setCarried(null);
    },
    onPointerDown: (event: PointerEvent<HTMLElement>) => {
      if (event.button !== 0) return;
      // A second finger while a token is carried: that drag is the first finger's to finish.
      const held = press.current;
      if (held?.travelled && held.pointerId !== event.pointerId) return;
      press.current = {
        slotIndex: slot.index,
        pointerId: event.pointerId,
        x: event.clientX,
        y: event.clientY,
        travelled: false,
      };
      // The drag goes on when the pointer leaves the token; a webview without capture still gets
      // the moves made over the token itself.
      event.currentTarget.setPointerCapture?.(event.pointerId);
    },
    onPointerMove: (event: PointerEvent<HTMLElement>) => handlePointerMove(slot, event),
    onPointerUp: (event: PointerEvent<HTMLElement>) => handlePointerUp(slot, event),
    onPointerCancel: (event: PointerEvent<HTMLElement>) => {
      if (press.current?.pointerId !== event.pointerId) return;
      press.current = null;
      if (carried?.by === "pointer") setCarried(null);
    },
  });

  return { pointOf, tokenProps };
}
