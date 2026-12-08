import { act, renderHook } from "@testing-library/react";
import type { KeyboardEvent, PointerEvent } from "react";
import { describe, expect, it, vi } from "vitest";

import type { PitchSpot } from "../../store/generated/PitchSpot";
import type { TacticsPitchSlot } from "./TacticsTab.helpers";
import { usePitchPlacement } from "./usePitchPlacement";

/** A slot nobody has placed, drawn by its formation 40 across and 46 down: 54% up the pitch. */
function slotAt(index: number, x = 40, y = 46): TacticsPitchSlot {
  return { index, player: null, position: "Midfielder", rowLabel: "MID", x, y, spot: null };
}

/** A save the test answers when it chooses: `answer(true)` saved, `answer(false)` refused. */
interface Save {
  slotIndex: number;
  spot: PitchSpot;
  answer: (saved: boolean) => void;
}

/** The hook over a drawing 400 wide and 500 tall at the screen's corner, with saves held open. */
function renderPlacement() {
  const saves: Save[] = [];
  const onPlaceSlot = vi.fn(
    (slotIndex: number, spot: PitchSpot) =>
      new Promise<boolean>((answer) => {
        saves.push({ slotIndex, spot, answer });
      }),
  );
  const drawing = {
    current: {
      getBoundingClientRect: () => ({ left: 0, top: 0, width: 400, height: 500 }),
    } as HTMLElement,
  };
  const { result } = renderHook(() =>
    usePitchPlacement({ drawing, onPlaceSlot, announce: vi.fn() }),
  );

  const key = (slot: TacticsPitchSlot, pressed: string) =>
    act(() => {
      result.current
        .tokenProps(slot)
        .onKeyDown({ key: pressed, preventDefault: () => {} } as KeyboardEvent<HTMLElement>);
    });
  const pointer = (clientX: number, clientY: number, pointerId: number) =>
    ({
      button: 0,
      pointerId,
      clientX,
      clientY,
      currentTarget: {},
    }) as unknown as PointerEvent<HTMLElement>;
  /** Presses `slot`'s token with finger `pointerId` and carries it to (x, y) of the screen. */
  const carry = (slot: TacticsPitchSlot, to: { x: number; y: number }, pointerId: number) =>
    act(() => {
      const props = result.current.tokenProps(slot);
      props.onPointerDown(pointer(160, 230, pointerId));
      props.onPointerMove(pointer(to.x, to.y, pointerId));
    });
  const letGo = (slot: TacticsPitchSlot, at: { x: number; y: number }, pointerId: number) =>
    act(() => {
      result.current.tokenProps(slot).onPointerUp(pointer(at.x, at.y, pointerId));
    });
  /** Lifts `slot`, carries it `presses` arrow presses, and drops it. */
  const carryByKeys = (slot: TacticsPitchSlot, arrow: string, presses: number) => {
    key(slot, " ");
    for (let press = 0; press < presses; press += 1) key(slot, arrow);
    key(slot, " ");
  };
  const answer = (save: Save, saved: boolean) =>
    act(async () => {
      save.answer(saved);
    });

  return { result, saves, onPlaceSlot, key, carry, letGo, carryByKeys, answer };
}

describe("usePitchPlacement while a save is out", () => {
  /**
   * Given a slot drawn 54% up the pitch, dropped at 60 and still saving
   * When it is lifted again
   * Then it is lifted from 60, where the save will put it, not from 54 where it is still saved.
   */
  it("lifts a slot from where its unanswered drop put it", () => {
    const { result, key, carryByKeys } = renderPlacement();
    const slot = slotAt(6);
    carryByKeys(slot, "ArrowUp", 3);

    key(slot, " ");

    expect(result.current.pointOf(slot)).toEqual({ x: 40, y: 40 });
  });

  /**
   * Given a slot saved 54% up the pitch, dropped at 60 and still saving
   * When it is lifted, carried back down to 54 and dropped
   * Then that drop is saved too, as 54: it is where the slot is saved now, but not where the save
   *      still out will leave it, and the manager's last drop must be what stands.
   */
  it("saves a drop back where the slot is still saved", () => {
    const { saves, carryByKeys } = renderPlacement();
    const slot = slotAt(6);
    carryByKeys(slot, "ArrowUp", 3);

    carryByKeys(slot, "ArrowDown", 3);

    expect(saves.map((save) => save.spot)).toEqual([
      { depth: 60, lateral: 40 },
      { depth: 54, lateral: 40 },
    ]);
  });

  /**
   * Given a slot dropped at 60 and still saving
   * When it is lifted and dropped again without being carried anywhere
   * Then nothing more is saved, and it is still drawn at 60: it was dropped where it already
   *      stands.
   */
  it("saves nothing for a drop where the unanswered drop already put the slot", () => {
    const { result, saves, carryByKeys } = renderPlacement();
    const slot = slotAt(6);
    carryByKeys(slot, "ArrowUp", 3);

    carryByKeys(slot, "ArrowUp", 0);

    expect(saves).toHaveLength(1);
    expect(result.current.pointOf(slot)).toEqual({ x: 40, y: 40 });
  });

  /**
   * Given two slots each dropped somewhere new, both still saving
   * When the first slot's save is answered
   * Then the second is still drawn where it was dropped: each drop is shown until its own save is
   *      answered, and while both were out each was drawn at its own drop.
   */
  it("keeps each dropped slot drawn where it was dropped until its own save is answered", async () => {
    const { result, saves, carryByKeys, answer } = renderPlacement();
    const first = slotAt(6);
    const second = slotAt(7, 60, 46);
    carryByKeys(first, "ArrowUp", 3);
    carryByKeys(second, "ArrowUp", 5);
    expect(result.current.pointOf(first)).toEqual({ x: 40, y: 40 });
    expect(result.current.pointOf(second)).toEqual({ x: 60, y: 36 });

    await answer(saves[0], true);

    expect(result.current.pointOf(second)).toEqual({ x: 60, y: 36 });
  });

  /**
   * Given a slot dropped at 60 and then at 66, both saves still out
   * When the first save is answered
   * Then the slot is still drawn at 66: the first answer does not take the second drop's place.
   */
  it("keeps a slot at its latest drop when an earlier save of it is answered", async () => {
    const { result, saves, carryByKeys, answer } = renderPlacement();
    const slot = slotAt(6);
    carryByKeys(slot, "ArrowUp", 3);
    carryByKeys(slot, "ArrowUp", 3);

    await answer(saves[0], true);

    expect(saves[1].spot).toEqual({ depth: 66, lateral: 40 });
    expect(result.current.pointOf(slot)).toEqual({ x: 40, y: 34 });
  });

  /**
   * Given a slot dropped at 60, whose save is refused
   * When the refusal arrives
   * Then the slot is drawn back where the game has it.
   */
  it("puts a slot back where the game has it when its save is refused", async () => {
    const { result, saves, carryByKeys, answer } = renderPlacement();
    const slot = slotAt(6);
    carryByKeys(slot, "ArrowUp", 3);

    await answer(saves[0], false);

    expect(result.current.pointOf(slot)).toEqual({ x: 40, y: 46 });
  });
});

describe("usePitchPlacement with two fingers", () => {
  /**
   * Given a slot carried by one finger
   * When a second finger presses another slot's token, and the first finger then lets go half way
   *      across the drawing and a fifth of the way down it
   * Then the first slot is saved where it was let go (80% up the pitch, 50 across), and the second
   *      finger's release saves nothing: a drag is its first finger's.
   */
  it("keeps a drag with the finger that began it", () => {
    const { result, saves, carry, letGo } = renderPlacement();
    const dragged = slotAt(6);
    const other = slotAt(7, 60, 46);
    carry(dragged, { x: 180, y: 150 }, 1);

    act(() => {
      result.current.tokenProps(other).onPointerDown({
        button: 0,
        pointerId: 2,
        clientX: 240,
        clientY: 230,
        currentTarget: {},
      } as unknown as PointerEvent<HTMLElement>);
    });
    letGo(dragged, { x: 200, y: 100 }, 1);
    letGo(other, { x: 240, y: 230 }, 2);

    expect(saves.map((save) => [save.slotIndex, save.spot])).toEqual([
      [6, { depth: 80, lateral: 50 }],
    ]);
  });
});
