import { act, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { FormationPitch } from "./FormationPitch";
import type { EnginePlayerData } from "./types";

// The key, followed by what it was given: the announcements carry names, and a test has to see
// which.
vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) =>
      options ? `${key} ${JSON.stringify(options)}` : key,
  }),
}));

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

/**
 * The pitch with pickable, movable tokens, laid out 400 wide and 500 tall at the screen's corner.
 * `queuedOffIds` are the players lined up to come off.
 */
function renderPitch(players: EnginePlayerData[] = eleven(), queuedOffIds?: Set<string>): Rendered {
  const onPlayerClick = vi.fn();
  const onPlayerMove = vi.fn();
  const { container } = render(
    <FormationPitch
      formation="4-4-2"
      players={players}
      queuedOffIds={queuedOffIds}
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

/**
 * The point of the pitch a token's place stands for. Its style holds the token inside the pitch's
 * edges with `clamp()`, which the test DOM cannot read, so the point is read from the variables
 * the style carries it in.
 */
const drawnAt = (place: HTMLElement) => ({
  left: place.style.getPropertyValue("--token-x"),
  top: place.style.getPropertyValue("--token-y"),
});

/** How far from each edge of the pitch a token's place is held: the token's reach. */
const heldInsideBy = (place: HTMLElement) => ({
  x: place.style.getPropertyValue("--token-reach-x"),
  y: place.style.getPropertyValue("--token-reach-y"),
});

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

    expect(drawnAt(token("M2"))).toEqual({ left: "37%", top: "32%" });
    expect(drawnAt(token("M3"))).toEqual({ left: "60%", top: "46%" });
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
    expect(drawnAt(dragged)).toEqual({ left: "45%", top: "30%" });
    fireEvent.pointerMove(dragged, { pointerId: 1, clientX: 200, clientY: 100 });
    fireEvent.pointerUp(dragged, { pointerId: 1, clientX: 200, clientY: 100 });

    expect(onPlayerMove).toHaveBeenCalledWith("m2", {
      kind: "place",
      spot: { depth: 80, lateral: 50 },
    });
    // Let go, he waits where the formation has him until the match answers with his new spot.
    expect(drawnAt(dragged)).toEqual({ left: "40%", top: "46%" });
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
  describe("Alt and an arrow pressed again before the match has answered", () => {
    const up = { key: "ArrowUp", altKey: true };

    /**
     * Given a midfielder drawn 54% up the pitch, on a screen whose match has not answered yet
     * When Alt and the up arrow are pressed twice
     * Then the screen is told 56 and then 58: the second press carries on from where the first
     *      sends him, not from where he is still drawn.
     */
    it("carries on from where the unanswered press sends the player", () => {
      const onPlayerMove = vi.fn(() => new Promise<undefined>(() => {}));
      render(
        <FormationPitch
          formation="4-4-2"
          players={eleven()}
          onPlayerMove={onPlayerMove}
          onPlayerClick={vi.fn()}
        />,
      );

      fireEvent.keyDown(token("M2"), up);
      fireEvent.keyDown(token("M2"), up);

      expect(onPlayerMove).toHaveBeenNthCalledWith(1, "m2", {
        kind: "place",
        spot: { depth: 56, lateral: 40 },
      });
      expect(onPlayerMove).toHaveBeenNthCalledWith(2, "m2", {
        kind: "place",
        spot: { depth: 58, lateral: 40 },
      });
    });

    /**
     * Given a midfielder drawn 54% up the pitch, whose move up was answered with him stood at 56
     * When Alt and the up arrow are pressed again
     * Then the screen is told 58: he is moved on from where the match now has him.
     */
    it("carries on from where the match put the player once it has answered", async () => {
      const onPlayerMove = vi.fn(() => Promise.resolve(undefined));
      const pitch = (players: EnginePlayerData[]) => (
        <FormationPitch
          formation="4-4-2"
          players={players}
          onPlayerMove={onPlayerMove}
          onPlayerClick={vi.fn()}
        />
      );
      const { rerender } = render(pitch(eleven()));

      fireEvent.keyDown(token("M2"), up);
      await act(async () => {});
      rerender(pitch(eleven({ m2: { pitch_spot: { depth: 56, lateral: 40 } } })));
      fireEvent.keyDown(token("M2"), up);

      expect(onPlayerMove).toHaveBeenNthCalledWith(2, "m2", {
        kind: "place",
        spot: { depth: 58, lateral: 40 },
      });
    });

    /**
     * Given a midfielder drawn 54% up the pitch, whose move up the match refused: it has answered,
     *       and he is still drawn where he was
     * When Alt and the up arrow are pressed again
     * Then the screen is told 56 again: a refused move is not carried on from.
     */
    it("starts again from where the player is drawn once a move was refused", async () => {
      const onPlayerMove = vi.fn(() => Promise.resolve(undefined));
      render(
        <FormationPitch
          formation="4-4-2"
          players={eleven()}
          onPlayerMove={onPlayerMove}
          onPlayerClick={vi.fn()}
        />,
      );

      fireEvent.keyDown(token("M2"), up);
      await act(async () => {});
      fireEvent.keyDown(token("M2"), up);

      expect(onPlayerMove).toHaveBeenNthCalledWith(2, "m2", {
        kind: "place",
        spot: { depth: 56, lateral: 40 },
      });
    });
  });

  /**
   * Given a midfielder carried by one finger
   * When a second finger presses another midfielder's token, and the first finger then lets go
   *      on open pitch
   * Then the first midfielder's move is reported where he was let go and his token is no longer
   *      carried, and the second finger's release moves nobody: a drag is its first finger's.
   */
  it("keeps a drag with the finger that began it", () => {
    const { onPlayerMove } = renderPitch();
    const dragged = token("M2");
    const other = token("M3");

    fireEvent.pointerDown(dragged, { button: 0, pointerId: 1, clientX: 160, clientY: 230 });
    fireEvent.pointerMove(dragged, { pointerId: 1, clientX: 180, clientY: 150 });
    fireEvent.pointerDown(other, { button: 0, pointerId: 2, clientX: 240, clientY: 230 });
    fireEvent.pointerUp(dragged, { pointerId: 1, clientX: 200, clientY: 100 });
    fireEvent.pointerUp(other, { pointerId: 2, clientX: 240, clientY: 230 });

    expect(onPlayerMove).toHaveBeenCalledTimes(1);
    expect(onPlayerMove).toHaveBeenCalledWith("m2", {
      kind: "place",
      spot: { depth: 80, lateral: 50 },
    });
    expect(drawnAt(dragged)).toEqual({ left: "40%", top: "46%" });
  });

  describe("a player lined up to come off", () => {
    /**
     * Given a midfielder lined up to come off
     * When his token is dragged to open pitch, and when Alt and an arrow are pressed on it
     * Then nothing is reported either time and his token does not leave its place: the token is
     *      shown as unavailable, and it is.
     */
    it("cannot be moved", () => {
      const { onPlayerMove } = renderPitch(eleven(), new Set(["m2"]));
      const comingOff = token("M2");

      fireEvent.pointerDown(comingOff, { button: 0, pointerId: 1, clientX: 160, clientY: 230 });
      fireEvent.pointerMove(comingOff, { pointerId: 1, clientX: 180, clientY: 150 });
      expect(drawnAt(comingOff)).toEqual({ left: "40%", top: "46%" });
      fireEvent.pointerUp(comingOff, { pointerId: 1, clientX: 200, clientY: 100 });
      fireEvent.keyDown(comingOff, { key: "ArrowUp", altKey: true });

      expect(onPlayerMove).not.toHaveBeenCalled();
    });

    /**
     * Given a striker lined up to come off, and a midfielder dragged onto his token
     * When the midfielder is let go
     * Then nothing is reported: the two do not swap.
     */
    it("is not swapped with a teammate let go on him", () => {
      const { onPlayerMove } = renderPitch(eleven(), new Set(["f1"]));

      drag("M2", { x: 132, y: 110 });

      expect(onPlayerMove).not.toHaveBeenCalled();
    });

    /**
     * Given a striker lined up to come off
     * When another player, a midfielder, is dragged to open pitch
     * Then that move is reported as ever: only the player coming off is held.
     */
    it("leaves his teammates free to move", () => {
      const { onPlayerMove } = renderPitch(eleven(), new Set(["f1"]));

      drag("M2", { x: 200, y: 250 });

      expect(onPlayerMove).toHaveBeenCalledWith("m2", {
        kind: "place",
        spot: { depth: 50, lateral: 50 },
      });
    });
  });

  describe("a player stood on the edge of the pitch", () => {
    const inTheCorner = () => eleven({ m2: { pitch_spot: { depth: 0, lateral: 100 } } });

    /**
     * Given a midfielder stood in his own right-hand corner: the bottom right of the drawing
     * When the pitch is drawn with its own small tokens
     * Then his place still stands for that corner, and it is held a small token's reach inside
     *      every edge, so the token is drawn whole on the pitch.
     */
    it("keeps his spot and holds his token inside the pitch", () => {
      renderPitch(inTheCorner());

      expect(drawnAt(token("M2"))).toEqual({ left: "100%", top: "100%" });
      expect(heldInsideBy(token("M2"))).toEqual({ x: "1.5rem", y: "1.5rem" });
    });

    /**
     * Given a screen that draws larger tokens of its own and says how far they reach
     * When the pitch is drawn
     * Then a token's place is held that far inside the edges instead.
     */
    it("holds a larger token further inside when the screen says how far it reaches", () => {
      render(
        <FormationPitch
          formation="4-4-2"
          players={inTheCorner()}
          tokenReach={{ x: 3.25, y: 3 }}
          onPlayerClick={vi.fn()}
        />,
      );

      expect(heldInsideBy(token("M2"))).toEqual({ x: "3.25rem", y: "3rem" });
    });
  });

  describe("a key pressed before the match has answered a drag", () => {
    const up = { key: "ArrowUp", altKey: true };
    const unanswered = () => vi.fn(() => new Promise<undefined>(() => {}));

    /** The pitch laid out 400 by 500, on a screen whose match answers nothing yet. */
    function renderUnanswered() {
      const onPlayerMove = unanswered();
      const { container } = render(
        <FormationPitch
          formation="4-4-2"
          players={eleven()}
          onPlayerClick={vi.fn()}
          onPlayerMove={onPlayerMove}
        />,
      );
      vi.spyOn(container.firstElementChild as HTMLElement, "getBoundingClientRect").mockReturnValue(
        {
          left: 0,
          top: 0,
          width: 400,
          height: 500,
          right: 400,
          bottom: 500,
          x: 0,
          y: 0,
          toJSON: () => ({}),
        },
      );
      return onPlayerMove;
    }

    /**
     * Given a midfielder dragged to open pitch, 80% up it and half way across, not yet answered
     * When Alt and the up arrow are pressed on him
     * Then the screen is told 82: he is moved on from where the drag put him, not from where he
     *      is still drawn.
     */
    it("carries on from where the drag put the player", () => {
      const onPlayerMove = renderUnanswered();

      drag("M2", { x: 200, y: 100 });
      fireEvent.keyDown(token("M2"), up);

      expect(onPlayerMove).toHaveBeenNthCalledWith(2, "m2", {
        kind: "place",
        spot: { depth: 82, lateral: 50 },
      });
    });

    /**
     * Given a midfielder dragged onto a striker, so the two swap, not yet answered
     * When Alt and the up arrow are pressed on the midfielder
     * Then the screen is told two points up from where the striker stands (78% up, 33 across):
     *      the swap puts him there.
     */
    it("carries on from the place a swap gives the player", () => {
      const onPlayerMove = renderUnanswered();

      drag("M2", { x: 132, y: 110 });
      fireEvent.keyDown(token("M2"), up);

      expect(onPlayerMove).toHaveBeenNthCalledWith(2, "m2", {
        kind: "place",
        spot: { depth: 80, lateral: 33 },
      });
    });

    /**
     * Given a midfielder moved up by key to 56, not yet answered, and then another midfielder
     *       dragged to open pitch
     * When Alt and the up arrow are pressed again on the first
     * Then the screen is told 58: another player's drag does not forget where the first was sent.
     */
    it("keeps one player's unanswered move when another is dragged", () => {
      const onPlayerMove = renderUnanswered();

      fireEvent.keyDown(token("M3"), up);
      drag("M2", { x: 200, y: 100 });
      fireEvent.keyDown(token("M3"), up);

      expect(onPlayerMove).toHaveBeenNthCalledWith(3, "m3", {
        kind: "place",
        spot: { depth: 58, lateral: 60 },
      });
    });
  });

  describe("swapping two players from the keyboard", () => {
    const pick = { key: "Enter", altKey: true };

    /**
     * Given a pitch whose tokens can be moved
     * When Alt and Enter are pressed on a midfielder, and then on a striker
     * Then the midfielder is first shown and announced as picked, the pick itself picks nobody
     *      for the screen, and the second press tells the screen the two swap and lets him go.
     */
    it("picks one player with Alt and Enter and swaps him with the next", () => {
      const { onPlayerMove, onPlayerClick } = renderPitch();

      fireEvent.keyDown(token("M2"), pick);
      expect(token("M2")).toHaveAttribute("aria-pressed", "true");
      expect(screen.getByText('match.pitchMoves.picked {"name":"M2"}')).toHaveAttribute(
        "aria-live",
        "polite",
      );
      expect(onPlayerMove).not.toHaveBeenCalled();

      fireEvent.keyDown(token("F1"), pick);

      expect(onPlayerMove).toHaveBeenCalledTimes(1);
      expect(onPlayerMove).toHaveBeenCalledWith("m2", { kind: "swap", withPlayerId: "f1" });
      expect(token("M2")).toHaveAttribute("aria-pressed", "false");
      expect(onPlayerClick).not.toHaveBeenCalled();
    });

    /**
     * Given a midfielder picked for a swap
     * When Alt and Enter are pressed on him again
     * Then he is let go, it is announced, and nothing is told to the screen.
     */
    it("lets go of a player picked twice", () => {
      const { onPlayerMove } = renderPitch();

      fireEvent.keyDown(token("M2"), pick);
      fireEvent.keyDown(token("M2"), pick);

      expect(token("M2")).toHaveAttribute("aria-pressed", "false");
      expect(screen.getByText('match.pitchMoves.letGo {"name":"M2"}')).toBeInTheDocument();
      expect(onPlayerMove).not.toHaveBeenCalled();
    });

    /**
     * Given a midfielder lined up to come off
     * When Alt and Enter are pressed on him, and then on a striker
     * Then he is not picked, and the striker is: a player coming off is not swapped.
     */
    it("does not pick a player who is coming off", () => {
      const { onPlayerMove } = renderPitch(eleven(), new Set(["m2"]));

      fireEvent.keyDown(token("M2"), pick);
      fireEvent.keyDown(token("F1"), pick);

      expect(token("F1")).toHaveAttribute("aria-pressed", "true");
      expect(onPlayerMove).not.toHaveBeenCalled();
    });
  });

  describe("what a move is said to have done", () => {
    const pitchAnswering = (answer: () => unknown) => {
      const onPlayerMove = vi.fn(() => Promise.resolve(answer()));
      render(
        <FormationPitch
          formation="4-4-2"
          players={eleven()}
          hintId="how-to-move"
          onPlayerClick={vi.fn()}
          onPlayerMove={onPlayerMove as never}
        />,
      );
      return onPlayerMove;
    };

    /**
     * Given a screen whose match takes a move
     * When a midfielder is moved with Alt and an arrow, and then swapped with a striker
     * Then each is announced once the match has answered: he moved, and the two swapped.
     */
    it("announces a move and a swap the match took", async () => {
      pitchAnswering(() => undefined);

      fireEvent.keyDown(token("M2"), { key: "ArrowUp", altKey: true });
      await act(async () => {});
      expect(screen.getByText('match.pitchMoves.moved {"name":"M2"}')).toHaveAttribute(
        "aria-live",
        "polite",
      );

      fireEvent.keyDown(token("M2"), { key: "Enter", altKey: true });
      fireEvent.keyDown(token("F1"), { key: "Enter", altKey: true });
      await act(async () => {});
      expect(
        screen.getByText('match.pitchMoves.swapped {"name":"M2","other":"F1"}'),
      ).toBeInTheDocument();
    });

    /**
     * Given a screen whose match refuses a move and says why
     * When a midfielder is moved with Alt and an arrow
     * Then the reason is shown as an alert on the pitch, and he is not announced as moved; the
     *      alert is gone again at the next move the match takes.
     */
    it("shows why the match refused a move", async () => {
      let refuse = true;
      pitchAnswering(() => (refuse ? { refused: "Every line needs a player." } : undefined));

      fireEvent.keyDown(token("M2"), { key: "ArrowUp", altKey: true });
      await act(async () => {});

      expect(screen.getByRole("alert")).toHaveTextContent("Every line needs a player.");
      expect(screen.queryByText('match.pitchMoves.moved {"name":"M2"}')).toBeNull();

      refuse = false;
      fireEvent.keyDown(token("M2"), { key: "ArrowUp", altKey: true });
      await act(async () => {});
      expect(screen.queryByRole("alert")).toBeNull();
    });

    /**
     * Given a pitch told where its screen explains how players are moved
     * When it is looked at
     * Then the pitch, as a group, points at that explanation, so it is said once on entering it,
     *      and each movable token names its keyboard shortcuts.
     */
    it("points the pitch at the hint and names each token's shortcuts", () => {
      pitchAnswering(() => undefined);

      expect(screen.getByRole("group", { name: "tactics.pitch" })).toHaveAttribute(
        "aria-describedby",
        "how-to-move",
      );
      expect(token("M2").getAttribute("aria-keyshortcuts")).toContain("Alt+Enter");
    });
  });

  /**
   * Given a pitch with a player the screen has selected
   * When it is drawn
   * Then his token says it is pressed and the others say they are not.
   */
  it("says which player the screen has selected", () => {
    render(
      <FormationPitch
        formation="4-4-2"
        players={eleven()}
        selectedId="m2"
        onPlayerClick={vi.fn()}
      />,
    );

    expect(token("M2")).toHaveAttribute("aria-pressed", "true");
    expect(token("M3")).toHaveAttribute("aria-pressed", "false");
  });

  /**
   * Given a striker stood in his own right-hand corner, whose token the pitch therefore draws
   *       held inside the edges: on a pitch 400 by 500 with a 16-pixel rem, at 94% across and
   *       95.2% down
   * When a midfielder is dragged onto the token where it is drawn, and let go
   * Then the two swap: the drop is read against where the token is drawn, not against the corner
   *      its spot stands for, which the drop is too far from.
   */
  it("reads a drop on a token held inside the edge as a swap with him", () => {
    const { onPlayerMove } = renderPitch(
      eleven({ f1: { pitch_spot: { depth: 0, lateral: 100 } } }),
    );

    drag("M2", { x: 376, y: 475 });

    expect(onPlayerMove).toHaveBeenCalledTimes(1);
    expect(onPlayerMove).toHaveBeenCalledWith("m2", { kind: "swap", withPlayerId: "f1" });
  });

  /**
   * Given a pitch whose tokens can be moved
   * When a token is looked at
   * Then only its size is animated, and not at all for a reader who asked for less motion: its
   *      place is not, so a nudged token does not glide and a dragged one does not lag.
   */
  it("animates a token's size but not its place", () => {
    renderPitch();

    expect(token("M2")).not.toHaveClass("transition-all");
    expect(token("M2")).toHaveClass("transition-transform", "motion-reduce:transition-none");
  });
});
