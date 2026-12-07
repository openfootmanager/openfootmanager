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
 * nothing.
 */
export function usePitchPlacement({ drawing, onPlaceSlot, announce }: UsePitchPlacementArgs) {
  const [carried, setCarried] = useState<Carried | null>(null);
  // A dropped slot stays where it was dropped while its save is out; the game then draws it there,
  // or back where it was if the save was refused.
  const [dropped, setDropped] = useState<{ slotIndex: number; spot: PitchSpot } | null>(null);
  // The press under way. A ref: a drag's last move and its release can land in one frame, before
  // the state a render would read has caught up.
  const press = useRef<Press | null>(null);

  const spotUnder = (event: PointerEvent<HTMLElement>): PitchSpot | null => {
    const box = drawing.current?.getBoundingClientRect();
    return box ? spotAtPointer(box, event.clientX, event.clientY) : null;
  };

  const drop = async (slot: TacticsPitchSlot, spot: PitchSpot): Promise<void> => {
    setCarried(null);
    if (sameSpot(spot, spotOfSlot(slot))) return;
    setDropped({ slotIndex: slot.index, spot });
    const saved = await onPlaceSlot(slot.index, spot);
    setDropped(null);
    if (saved) announce("dropped", slot);
  };

  const isLiftedByKeys = (slot: TacticsPitchSlot): boolean =>
    carried?.by === "keys" && carried.slotIndex === slot.index;

  /** Where the drawing shows `slot` now: carried, dropped and awaiting its save, or at rest. */
  const pointOf = (slot: TacticsPitchSlot): PitchPoint => {
    if (carried?.slotIndex === slot.index) return pointOfSpot(carried.spot);
    if (dropped?.slotIndex === slot.index) return pointOfSpot(dropped.spot);
    return { x: slot.x, y: slot.y };
  };

  const handleKeyDown = (slot: TacticsPitchSlot, event: KeyboardEvent<HTMLElement>): void => {
    const lifted = carried && isLiftedByKeys(slot) ? carried : null;
    if (event.key === " " || event.key === "Enter") {
      event.preventDefault();
      if (lifted) {
        void drop(slot, lifted.spot);
      } else {
        setCarried({ slotIndex: slot.index, spot: spotOfSlot(slot), by: "keys" });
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
    press.current = null;
    if (!pressed || pressed.slotIndex !== slot.index || !pressed.travelled) return;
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
    onPointerCancel: () => {
      press.current = null;
      if (carried?.by === "pointer") setCarried(null);
    },
  });

  return { pointOf, tokenProps };
}
