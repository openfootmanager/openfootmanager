import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { useState } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import TacticsTab from "./TacticsTab";
import { resetTacticsLineupCache } from "../../hooks/useTacticsLineupProjection";
import { lineupOf } from "../../test-utils/slotPositionLineup";
import type { GameStateData } from "../../store/gameStore";
import type { PitchSpot } from "../../store/generated/PitchSpot";
import { familiarityState, makeGameState } from "../../test-utils/tacticsTabFixtures";

vi.mock("../../hooks/useFamiliarity", async () => {
  const { cannedFamiliarityModule } = await import("../../test-utils/familiarity");
  const { familiarityState } = await import("../../test-utils/tacticsTabFixtures");
  return cannedFamiliarityModule(
    (playerId) => familiarityState.players.get(playerId),
    () => familiarityState.arrived,
  );
});

vi.mock("../../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../../test-utils/positionTable");
  return cannedPositionsModule();
});

vi.mock("react-i18next", () => ({
  // The error banner pulls in utils/backendI18n -> i18n/index, which registers this plugin.
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    // The key, followed by what it was given: the placement strings carry a name or the shares,
    // and a test has to see which.
    t: (key: string, options?: string | Record<string, unknown>) => {
      if (typeof options === "string") return options;
      return options ? `${key} ${JSON.stringify(options)}` : key;
    },
    i18n: { language: "en" },
  }),
}));

vi.mock("../../hooks/useRatingTiers", async () => {
  const { cannedRatingTiersModule } = await import("../../test-utils/ratingTiers");
  return cannedRatingTiersModule();
});

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

const mockedInvoke = vi.mocked(invoke);

/** The slot of the fixture's second midfielder, "M2": the first centre midfielder of the 4-4-2. */
const M2_SLOT = 6;
/** Where a 4-4-2 draws that slot: 40% across its row, which lies 46% down the drawing. */
const M2_DRAWN = { left: "40%", top: "46%" };
/**
 * The point of the drawing a token's place stands for. The style holds the token inside the
 * pitch's edges with `clamp()`, which the test DOM cannot read, so the point is read from the
 * variables the style carries it in.
 */
const drawnAt = (place: HTMLElement | null) => ({
  left: place?.style.getPropertyValue("--token-x"),
  top: place?.style.getPropertyValue("--token-y"),
});
/**
 * What the backend says a placed slot does. Not what any rule would give a spot: the screen must
 * show the answer it was handed, not work one out.
 */
const SHARES = { defence: 0.1, midfield: 0.6, attack: 0.3 };
const SHARES_SHOWN = 'tactics.placement.shares {"defence":10,"midfield":60,"attack":30}';

/**
 * Standing a player on the Tactics pitch: an outfield token is dragged, or lifted and carried with
 * the keys, and the one `set_slot_spot` command saves where it was dropped.
 */
describe("TacticsTab placement", () => {
  beforeEach(() => {
    localStorage.clear();
    resetTacticsLineupCache();
    mockedInvoke.mockReset();
    familiarityState.arrived = true;
  });

  /**
   * A club whose backend keeps the spots it is given and answers the lineup for them, and a parent
   * that keeps the game the backend answers: placing a slot changes the game, so the lineup is
   * asked for again, as it is in the app. `refuse` makes the backend refuse every placement.
   */
  function renderPlaceableLineup(options: { placed?: PitchSpot; refuse?: string } = {}) {
    const gameState = makeGameState();
    const roster = gameState.players.filter((p) => p.team_id === "team1");
    const ids = gameState.teams[0].starting_xi_ids;
    let spots: (PitchSpot | null)[] = ids.map(() => null);
    if (options.placed) {
      spots[M2_SLOT] = options.placed;
      gameState.teams[0].slot_spots = [...spots];
    }
    mockedInvoke.mockImplementation(async (command: string, args?: unknown) => {
      if (command === "get_squad") return roster;
      if (command === "get_tactics_lineup") {
        const placements = spots.map((spot) => (spot ? { spot, ...SHARES } : null));
        return lineupOf(ids, undefined, placements);
      }
      if (command === "set_slot_spot") {
        if (options.refuse) throw options.refuse;
        const { slotIndex, spot } = args as { slotIndex: number; spot: PitchSpot | null };
        spots = spots.map((own, slot) => (slot === slotIndex ? spot : own));
        const placed = structuredClone(gameState);
        placed.teams[0].slot_spots = spots.some((own) => own !== null) ? [...spots] : [];
        return placed;
      }
      return gameState;
    });
    function Parent() {
      const [game, setGame] = useState<GameStateData>(gameState);
      return <TacticsTab gameState={game} onSelectPlayer={vi.fn()} onGameUpdate={setGame} />;
    }
    render(<Parent />);
  }

  /** The control that moves "M2": a button named for moving that player. */
  const M2_CONTROL = { name: /^tactics\.placement\.move .*"name":"M2"/ };
  const m2Token = () => screen.findByRole("button", M2_CONTROL);
  const m2TokenNow = () => screen.getByRole("button", M2_CONTROL);
  const placementsSaved = () =>
    mockedInvoke.mock.calls.filter(([command]) => command === "set_slot_spot");

  /** Gives the drawing a box of 400 by 500 at the screen's corner, as a laid-out page would. */
  function layOutTheDrawing() {
    const drawing = screen.getByRole("group", { name: "tactics.pitch" });
    vi.spyOn(drawing, "getBoundingClientRect").mockReturnValue({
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
  }

  /**
   * Given the club's lineup answered and nobody placed
   * When the pitch is looked at
   * Then an outfield player's token is a button a keyboard reaches, named for moving that player,
   *      and the goalkeeper's is not a control at all: he stands in goal.
   */
  it("offers each outfield token as a control and leaves the goalkeeper's as a drawing", async () => {
    renderPlaceableLineup();

    const token = await m2Token();
    expect(token.tagName).toBe("BUTTON");
    expect(token).toHaveAccessibleName(/^tactics\.placement\.move .*"name":"M2"/);
    expect(token).toHaveAttribute("aria-pressed", "false");

    const keeper = screen.getByTestId("pitch-player-gk1");
    expect(keeper.tagName).toBe("DIV");
    expect(within(keeper).queryByRole("button")).toBeNull();
    expect(keeper.closest('[aria-hidden="true"]')).not.toBeNull();
  });

  /**
   * Given a midfielder's token lifted with Space
   * When he is carried seven presses up the pitch and one to the left, and dropped with Space
   * Then the one set_slot_spot command is asked for his slot with the spot he was carried to (two
   *      points a press, from where the formation drew him), the token is drawn there from the
   *      game the backend answers, and the list of placed players says what the backend says he
   *      does from there.
   */
  it("saves the spot a lifted player was carried to and shows what he does there", async () => {
    renderPlaceableLineup();
    const token = await m2Token();
    expect(drawnAt(token.parentElement)).toEqual(M2_DRAWN);

    token.focus();
    fireEvent.keyDown(token, { key: " " });
    expect(token).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByText('tactics.placement.lifted {"name":"M2"}')).toHaveAttribute(
      "aria-live",
      "polite",
    );
    for (let press = 0; press < 7; press += 1) fireEvent.keyDown(token, { key: "ArrowUp" });
    fireEvent.keyDown(token, { key: "ArrowLeft" });
    fireEvent.keyDown(token, { key: " " });

    await waitFor(() =>
      expect(mockedInvoke).toHaveBeenCalledWith("set_slot_spot", {
        careerToken: 0,
        slotIndex: M2_SLOT,
        spot: { depth: 68, lateral: 38 },
      }),
    );
    expect(placementsSaved()).toHaveLength(1);
    await waitFor(() =>
      expect(drawnAt(m2TokenNow().parentElement)).toEqual({
        left: "38%",
        top: "32%",
      }),
    );
    expect(await screen.findByText(SHARES_SHOWN)).toBeInTheDocument();
    expect(m2TokenNow()).toHaveAttribute("aria-pressed", "false");
  });

  /**
   * Given a midfielder's token lifted and carried three presses up the pitch
   * When Escape is pressed
   * Then he is put back where he stood, nothing is saved, and the screen says he was put back.
   */
  it("puts a lifted player back on Escape and saves nothing", async () => {
    renderPlaceableLineup();
    const token = await m2Token();

    token.focus();
    fireEvent.keyDown(token, { key: "Enter" });
    for (let press = 0; press < 3; press += 1) fireEvent.keyDown(token, { key: "ArrowUp" });
    expect(drawnAt(token.parentElement)).toEqual({ left: "40%", top: "40%" });
    fireEvent.keyDown(token, { key: "Escape" });

    expect(drawnAt(token.parentElement)).toEqual(M2_DRAWN);
    expect(token).toHaveAttribute("aria-pressed", "false");
    expect(screen.getByText('tactics.placement.putBack {"name":"M2"}')).toHaveAttribute(
      "aria-live",
      "polite",
    );
    expect(placementsSaved()).toHaveLength(0);
  });

  /**
   * Given a midfielder's token that was never lifted
   * When an arrow key is pressed on it
   * Then he stays where he is and nothing is saved: the arrows carry only a lifted player.
   */
  it("does not move a player who was not lifted", async () => {
    renderPlaceableLineup();
    const token = await m2Token();

    token.focus();
    fireEvent.keyDown(token, { key: "ArrowUp" });

    expect(drawnAt(token.parentElement)).toEqual(M2_DRAWN);
    expect(placementsSaved()).toHaveLength(0);
  });

  /**
   * Given the drawing laid out 400 wide and 500 tall
   * When a midfielder's token is pressed, dragged to the middle of the drawing a fifth of the way
   *      down it, and let go
   * Then set_slot_spot is asked for his slot with the spot under the pointer: half way across and
   *      80% up the pitch.
   */
  it("saves the spot a dragged player was let go at", async () => {
    renderPlaceableLineup();
    const token = await m2Token();
    layOutTheDrawing();

    fireEvent.pointerDown(token, { button: 0, pointerId: 1, clientX: 160, clientY: 230 });
    fireEvent.pointerMove(token, { pointerId: 1, clientX: 180, clientY: 150 });
    expect(drawnAt(token.parentElement)).toEqual({ left: "45%", top: "30%" });
    fireEvent.pointerMove(token, { pointerId: 1, clientX: 200, clientY: 100 });
    fireEvent.pointerUp(token, { pointerId: 1, clientX: 200, clientY: 100 });

    await waitFor(() =>
      expect(mockedInvoke).toHaveBeenCalledWith("set_slot_spot", {
        careerToken: 0,
        slotIndex: M2_SLOT,
        spot: { depth: 80, lateral: 50 },
      }),
    );
    expect(placementsSaved()).toHaveLength(1);
  });

  /**
   * Given the drawing laid out
   * When a midfielder's token is pressed and let go without the pointer travelling (a click)
   * Then nothing is saved: a click is not a placement.
   */
  it("saves nothing for a press that does not travel", async () => {
    renderPlaceableLineup();
    const token = await m2Token();
    layOutTheDrawing();

    fireEvent.pointerDown(token, { button: 0, pointerId: 1, clientX: 160, clientY: 230 });
    fireEvent.pointerMove(token, { pointerId: 1, clientX: 161, clientY: 231 });
    fireEvent.pointerUp(token, { pointerId: 1, clientX: 161, clientY: 231 });

    expect(drawnAt(token.parentElement)).toEqual(M2_DRAWN);
    expect(placementsSaved()).toHaveLength(0);
  });

  /**
   * Given a club that already stood a midfielder 68% up the pitch and 37% across it
   * When the screen opens, and then his Reset position button is pressed
   * Then he is drawn at his spot and listed with what the backend says he does there; the reset
   *      asks set_slot_spot for his slot with no spot, and he is back where the formation draws
   *      him and off the list.
   */
  it("lists a placed player with his shares and puts him back on reset", async () => {
    renderPlaceableLineup({ placed: { depth: 68, lateral: 37 } });

    const token = await m2Token();
    expect(drawnAt(token.parentElement)).toEqual({ left: "37%", top: "32%" });
    expect(await screen.findByText(SHARES_SHOWN)).toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("button", { name: 'tactics.placement.resetLabel {"name":"M2"}' }),
    );

    await waitFor(() =>
      expect(mockedInvoke).toHaveBeenCalledWith("set_slot_spot", {
        careerToken: 0,
        slotIndex: M2_SLOT,
        spot: null,
      }),
    );
    await waitFor(() => expect(drawnAt(m2TokenNow().parentElement)).toEqual(M2_DRAWN));
    expect(screen.queryByText(SHARES_SHOWN)).toBeNull();
    expect(screen.queryByText("tactics.placement.placedHeading")).toBeNull();
  });

  /**
   * Given nobody placed
   * When the pitch is looked at
   * Then there is no list of placed players: it has nothing to say.
   */
  it("shows no list of placed players while nobody is placed", async () => {
    renderPlaceableLineup();
    await m2Token();

    expect(screen.queryByText("tactics.placement.placedHeading")).toBeNull();
  });

  /**
   * Given a midfielder the manager stood on the team's own goal line, half way across
   * When the pitch is drawn
   * Then his token's place still stands for that spot, the bottom edge of the drawing: he keeps
   *      the spot he was given, and the style draws his token inside the pitch from there.
   */
  it("keeps the spot of a player stood on the edge of the pitch", async () => {
    renderPlaceableLineup({ placed: { depth: 0, lateral: 50 } });

    const token = await m2Token();

    expect(drawnAt(token.parentElement)).toEqual({ left: "50%", top: "100%" });
  });

  /**
   * Given a backend that refuses the placement
   * When a lifted midfielder is carried and dropped
   * Then the alert says the placement did not save, he is drawn back where the formation has him,
   *      and he is not listed as placed.
   */
  it("puts the player back and says so when the placement is refused", async () => {
    renderPlaceableLineup({ refuse: "be.error.slotSpotOffThePitch" });
    const token = await m2Token();

    token.focus();
    fireEvent.keyDown(token, { key: " " });
    fireEvent.keyDown(token, { key: "ArrowUp" });
    fireEvent.keyDown(token, { key: " " });

    expect(await screen.findByRole("alert")).toBeInTheDocument();
    await waitFor(() => expect(drawnAt(m2TokenNow().parentElement)).toEqual(M2_DRAWN));
    expect(screen.queryByText("tactics.placement.placedHeading")).toBeNull();
  });

  /**
   * Given a change of formation to 4-3-3 that the backend has not answered yet, so the pitch
   *       still draws the 4-4-2
   * When a midfielder is lifted, carried and dropped on that pitch, and the change is then answered
   * Then his placement is not saved: his slot was one of the 4-4-2, and the same number in the
   *      4-3-3 is another slot, whose spot the change of shape has just cleared.
   */
  it("does not save a drop made on the pitch of a formation that has since changed", async () => {
    renderPlaceableLineup();
    const token = await m2Token();
    const placeable = mockedInvoke.getMockImplementation();
    let answerFormationChange: (game: GameStateData) => void = () => {};
    mockedInvoke.mockImplementation((command: string, args?: unknown) =>
      command === "set_formation"
        ? new Promise((resolve) => {
            answerFormationChange = resolve;
          })
        : (placeable?.(command, args as never) ?? Promise.resolve(undefined)),
    );
    const reshaped = makeGameState();
    reshaped.teams[0].formation = "4-3-3";

    fireEvent.click(screen.getByRole("combobox", { name: "tactics.formation" }));
    fireEvent.click(screen.getByRole("option", { name: "4-3-3" }));
    await waitFor(() =>
      expect(mockedInvoke).toHaveBeenCalledWith("set_formation", expect.anything()),
    );
    token.focus();
    fireEvent.keyDown(token, { key: " " });
    fireEvent.keyDown(token, { key: "ArrowUp" });
    fireEvent.keyDown(token, { key: " " });
    await act(async () => {
      answerFormationChange(reshaped);
      // The queued placement's turn comes a task after the change of shape is answered.
      await new Promise((resolve) => setTimeout(resolve, 0));
    });

    expect(placementsSaved()).toHaveLength(0);
  });

  /**
   * Given a change of play style the backend has answered, the formation still the 4-4-2
   * When a midfielder is lifted, carried and dropped
   * Then his placement is saved as ever: only a change of shape puts a drop out of date.
   */
  it("still saves a drop made after a change that left the formation alone", async () => {
    renderPlaceableLineup();
    const token = await m2Token();

    fireEvent.click(screen.getByRole("combobox", { name: "tactics.playStyle" }));
    fireEvent.click(screen.getAllByRole("option")[1]);
    await waitFor(() =>
      expect(mockedInvoke).toHaveBeenCalledWith("set_play_style", expect.anything()),
    );
    token.focus();
    fireEvent.keyDown(token, { key: " " });
    fireEvent.keyDown(token, { key: "ArrowUp" });
    fireEvent.keyDown(token, { key: " " });

    await waitFor(() => expect(placementsSaved()).toHaveLength(1));
  });
});
