import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { FormationPitch } from "./FormationPitch";
import type { EnginePlayerData } from "./types";

function player(id: string, position: string, over: Partial<EnginePlayerData> = {}) {
  return {
    id,
    name: id.toUpperCase(),
    position,
    ovr: 70,
    condition: 100,
    pace: 60,
    stamina: 60,
    strength: 60,
    agility: 60,
    passing: 60,
    shooting: 60,
    tackling: 60,
    dribbling: 60,
    defending: 60,
    positioning: 60,
    vision: 60,
    decisions: 60,
    composure: 60,
    aggression: 60,
    teamwork: 60,
    leadership: 60,
    handling: 60,
    reflexes: 60,
    aerial: 60,
    traits: [],
    role: "Standard",
    ...over,
  } satisfies EnginePlayerData;
}

/**
 * A 4-4-2 in slot order. The pitch draws the keeper at (50, 88), the back four and the midfield
 * four at 20, 40, 60 and 80 across (70 and 46 down), and the strikers at 33 and 67 across, 22 down:
 * "m2" stands at (40, 46) and "f1" at (33, 22).
 */
function eleven(over: Record<string, Partial<EnginePlayerData>> = {}): EnginePlayerData[] {
  const slots: [string, string][] = [
    ["gk", "Goalkeeper"],
    ["d1", "Defender"],
    ["d2", "Defender"],
    ["d3", "Defender"],
    ["d4", "Defender"],
    ["m1", "Midfielder"],
    ["m2", "Midfielder"],
    ["m3", "Midfielder"],
    ["m4", "Midfielder"],
    ["f1", "Forward"],
    ["f2", "Forward"],
  ];
  return slots.map(([id, position]) => player(id, position, over[id]));
}

interface Rendered {
  onPlayerClick: ReturnType<typeof vi.fn>;
  onPlayerMove: ReturnType<typeof vi.fn>;
}

/** The pitch with pickable, movable tokens, laid out 400 wide and 500 tall at the screen's corner. */
function renderPitch(players: EnginePlayerData[] = eleven()): Rendered {
  const onPlayerClick = vi.fn();
  const onPlayerMove = vi.fn();
  const { container } = render(
    <FormationPitch
      formation="4-4-2"
      players={players}
      onPlayerClick={onPlayerClick}
      onPlayerMove={onPlayerMove}
    />,
  );
  vi.spyOn(container.firstElementChild as HTMLElement, "getBoundingClientRect").mockReturnValue({
    left: 0,
    top: 0,
    width: 400,
    height: 500,
    right: 400,
    bottom: 500,
    x: 0,
    y: 0,
    toJSON: () => ({}),
  });
  return { onPlayerClick, onPlayerMove };
}

const token = (name: string) => screen.getByRole("button", { name });

/** Presses `name`'s token where it is drawn and drags it to (x, y) on the screen, then lets go. */
function drag(name: string, to: { x: number; y: number }) {
  const dragged = token(name);
  fireEvent.pointerDown(dragged, { button: 0, pointerId: 1, clientX: 160, clientY: 230 });
  fireEvent.pointerMove(dragged, { pointerId: 1, clientX: 150, clientY: 180 });
  fireEvent.pointerMove(dragged, { pointerId: 1, clientX: to.x, clientY: to.y });
  fireEvent.pointerUp(dragged, { pointerId: 1, clientX: to.x, clientY: to.y });
}

describe("FormationPitch", () => {
  /**
   * Given a midfielder whose slot was stood 68% up the pitch and 37% across it, and a midfielder
   *       beside him whose slot nobody stood anywhere
   * When the pitch is drawn
   * Then the first is drawn at his spot (37 from the left, 32 from the top: the side attacks up
   *      the screen) and the second where the formation has him.
   */
  it("draws a player at the spot his slot was stood at", () => {
    renderPitch(eleven({ m2: { pitch_spot: { depth: 68, lateral: 37 } } }));

    expect(token("M2")).toHaveStyle({ left: "37%", top: "32%" });
    expect(token("M3")).toHaveStyle({ left: "60%", top: "46%" });
  });

  /**
   * Given a pitch whose tokens can be moved
   * When a midfielder's token is dragged onto a striker's and let go
   * Then the screen is told the two swap, and no one was picked by it.
   */
  it("reports a swap when a player is let go on a teammate", () => {
    const { onPlayerMove, onPlayerClick } = renderPitch();

    drag("M2", { x: 132, y: 110 });

    expect(onPlayerMove).toHaveBeenCalledTimes(1);
    expect(onPlayerMove).toHaveBeenCalledWith("m2", { kind: "swap", withPlayerId: "f1" });
    expect(onPlayerClick).not.toHaveBeenCalled();
  });

  /**
   * Given a pitch whose tokens can be moved
   * When a midfielder's token is dragged to open pitch, half way across and a fifth of the way down
   * Then while he is carried his token follows the pointer, and on letting go the screen is told
   *      he stands at that spot: 80% up the pitch, 50 across.
   */
  it("carries a dragged player and reports where he was let go on open pitch", () => {
    const { onPlayerMove } = renderPitch();
    const dragged = token("M2");

    fireEvent.pointerDown(dragged, { button: 0, pointerId: 1, clientX: 160, clientY: 230 });
    fireEvent.pointerMove(dragged, { pointerId: 1, clientX: 180, clientY: 150 });
    expect(dragged).toHaveStyle({ left: "45%", top: "30%" });
    fireEvent.pointerMove(dragged, { pointerId: 1, clientX: 200, clientY: 100 });
    fireEvent.pointerUp(dragged, { pointerId: 1, clientX: 200, clientY: 100 });

    expect(onPlayerMove).toHaveBeenCalledWith("m2", {
      kind: "place",
      spot: { depth: 80, lateral: 50 },
    });
    // Let go, he waits where the formation has him until the match answers with his new spot.
    expect(dragged).toHaveStyle({ left: "40%", top: "46%" });
  });

  /**
   * Given a pitch whose tokens can be picked and moved
   * When a token is pressed and let go without the pointer travelling, and clicked
   * Then the player is picked and nothing is moved: a click is still a pick.
   */
  it("still picks a player on a click", () => {
    const { onPlayerMove, onPlayerClick } = renderPitch();
    const picked = token("M2");

    fireEvent.pointerDown(picked, { button: 0, pointerId: 1, clientX: 160, clientY: 230 });
    fireEvent.pointerUp(picked, { pointerId: 1, clientX: 160, clientY: 230 });
    fireEvent.click(picked);

    expect(onPlayerClick).toHaveBeenCalledWith("m2");
    expect(onPlayerMove).not.toHaveBeenCalled();
  });

  /**
   * Given a drag that ended on the token it started on, so the browser follows it with a click
   * When that click arrives, and a real click after it
   * Then the first picks nobody (it is the end of the drag) and the second picks the player.
   */
  it("does not take the click that ends a drag for a pick", () => {
    const { onPlayerClick } = renderPitch();

    drag("M2", { x: 200, y: 100 });
    fireEvent.click(token("M2"));
    expect(onPlayerClick).not.toHaveBeenCalled();

    fireEvent.click(token("M2"));
    expect(onPlayerClick).toHaveBeenCalledTimes(1);
  });

  /**
   * Given a midfielder's token with the keyboard's focus, drawn at 40 across and 54% up the pitch
   * When Alt and the up arrow are pressed, and then the up arrow alone
   * Then the first tells the screen he stands two points further up, and the second does nothing:
   *      the arrows move a player only with Alt held.
   */
  it("moves the focused player two points with Alt and an arrow key", () => {
    const { onPlayerMove } = renderPitch();
    const focused = token("M2");

    fireEvent.keyDown(focused, { key: "ArrowUp", altKey: true });
    fireEvent.keyDown(focused, { key: "ArrowUp" });

    expect(onPlayerMove).toHaveBeenCalledTimes(1);
    expect(onPlayerMove).toHaveBeenCalledWith("m2", {
      kind: "place",
      spot: { depth: 56, lateral: 40 },
    });
  });

  /**
   * Given the goalkeeper's token
   * When it is dragged to open pitch, and when Alt and an arrow are pressed on it
   * Then nothing is reported either time: he stands in goal.
   */
  it("does not move the goalkeeper to open pitch", () => {
    const { onPlayerMove } = renderPitch();

    drag("GK", { x: 200, y: 250 });
    fireEvent.keyDown(token("GK"), { key: "ArrowUp", altKey: true });

    expect(onPlayerMove).not.toHaveBeenCalled();
  });

  /**
   * Given a token that holds a control of its own (the pre-match role select)
   * When a press that starts on that control travels and is let go
   * Then nothing is moved: the press is the control's.
   */
  it("leaves a press that starts on a control inside the token to that control", () => {
    const onPlayerMove = vi.fn();
    render(
      <FormationPitch
        formation="4-4-2"
        players={eleven()}
        onPlayerClick={vi.fn()}
        onPlayerMove={onPlayerMove}
        renderToken={(p) => <select aria-label={`Role of ${p.name}`} />}
      />,
    );
    const control = screen.getByRole("combobox", { name: "Role of M2" });

    fireEvent.pointerDown(control, { button: 0, pointerId: 1, clientX: 160, clientY: 230 });
    fireEvent.pointerMove(control, { pointerId: 1, clientX: 200, clientY: 100 });
    fireEvent.pointerUp(control, { pointerId: 1, clientX: 200, clientY: 100 });

    expect(onPlayerMove).not.toHaveBeenCalled();
  });
});
