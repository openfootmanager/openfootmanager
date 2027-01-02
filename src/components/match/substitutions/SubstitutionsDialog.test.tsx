import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { type ComponentProps, useState } from "react";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

import { i18nReady } from "../../../i18n";
import type { ConditionStatus, PlayerRole } from "../../../store/types";
import { sendMatchCommand } from "../matchCommands";
import type { EnginePlayerData, MatchSnapshot } from "../types";
import { useShapeChanges } from "../useShapeChanges";
import { SubstitutionsDialog } from "./SubstitutionsDialog";

vi.mock("../../../hooks/useMoraleBands", () => ({
  useMoraleBands: () => ({ 70: { label_key: "tactics.moraleLevels.poor", tone: "low" } }),
}));

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) =>
      options && !("defaultValue" in options) ? `${key} ${JSON.stringify(options)}` : key,
  }),
}));
vi.mock("../../../hooks/useRatingTiers", () => ({ useRatingTiers: () => () => "Rest" }));
vi.mock("../../../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../../../test-utils/positionTable");
  return cannedPositionsModule();
});
vi.mock("../matchCommands", () => ({ sendMatchCommand: vi.fn() }));
// A plain double: the engine's answer for each swap of the chain it is asked about. By the chain
// itself when `byChain` has it ("d2>b3|f2>b2"), else the roles in `chainRoles` by position in the
// chain when set, else `roleAfter` for every swap.
const engine = vi.hoisted(() => ({
  roleAfter: "Standard",
  chainRoles: undefined as string[] | undefined,
  byChain: {} as Record<string, string[]>,
  asked: [] as [string, string][][],
}));
vi.mock("../../../services/liveMatchService", () => ({
  getRolesAfterSubstitutions: (swaps: { offId: string; onId: string }[]) => {
    engine.asked.push(swaps.map((swap) => [swap.offId, swap.onId]));
    const chain = swaps.map((swap) => `${swap.offId}>${swap.onId}`).join("|");
    return Promise.resolve(
      engine.byChain[chain] ??
        swaps.map((_, index) => engine.chainRoles?.[index] ?? engine.roleAfter),
    );
  },
}));

const mockedSend = vi.mocked(sendMatchCommand);

beforeAll(async () => {
  await i18nReady;
});

const player = (id: string, name: string, position: string, ovr: number, condition: number) =>
  ({ id, name, position, ovr, condition, role: "Standard" }) as EnginePlayerData;

const ELEVEN = [
  player("gk", "Keeper", "Goalkeeper", 63, 88),
  player("d1", "Fullback", "Defender", 78, 71),
  player("d2", "Stopper", "Defender", 70, 82),
  player("d3", "Booked", "Defender", 76, 64),
  player("d4", "Rightback", "Defender", 67, 52),
  player("m1", "Winger", "Midfielder", 75, 33),
  player("m2", "Schulz", "Midfielder", 77, 77),
  player("m3", "Midfielder", "Midfielder", 72, 45),
  player("m4", "Hermans", "Midfielder", 71, 68),
  player("f1", "Dupont", "Forward", 77, 61),
  player("f2", "Nkosi", "Forward", 75, 38),
];
const BENCH = [
  player("b1", "Barbosa", "Goalkeeper", 59, 100),
  player("b2", "Maes", "Defender", 56, 100),
  player("b3", "Stevens", "Midfielder", 74, 100),
];

const ADMITTED: Record<string, string[]> = {
  d1: ["Standard", "AttackingFB"],
  d2: ["Standard", "Stopper", "CoverCB"],
};

function snapshot(subsMade = 0): MatchSnapshot {
  return {
    phase: "SecondHalf",
    current_minute: 58,
    home_team: {
      id: "t1",
      name: "Home FC",
      formation: "4-4-2",
      play_style: "Balanced",
      players: ELEVEN,
    },
    home_bench: BENCH,
    // The engine's word for what each starter's slot admits: the Fullback's slot takes the
    // full-back's roles, the Stopper's the centre-back's, the rest Standard only.
    home_admitted_roles: Object.fromEntries(
      ELEVEN.map((starter) => [starter.id, ADMITTED[starter.id] ?? ["Standard"]]),
    ),
    home_subs_made: subsMade,
    max_subs: 5,
    home_yellows: { d3: 1 },
    away_yellows: {},
    sent_off: [],
    injured_off: [],
    substitutions: [],
    events: [],
  } as unknown as MatchSnapshot;
}

const status = (band: string, tone: ConditionStatus["tone"]): ConditionStatus => ({
  band: band as ConditionStatus["band"],
  label_key: `be.condition.${band.toLowerCase()}`,
  tone,
});

/**
 * The dialog as a match screen drives it: its own snapshot, and formation changes sent through
 * `useShapeChanges`, so a request can be left unanswered while the manager carries on.
 */
function MatchHost(props: ComponentProps<typeof SubstitutionsDialog>) {
  const [current, setCurrent] = useState(props.snapshot);
  const shape = useShapeChanges("Home", setCurrent);
  return (
    <SubstitutionsDialog
      {...props}
      snapshot={current}
      onSnapshot={setCurrent}
      onFormationChange={shape.changeFormation}
      shapeFailure={shape.failure}
      formationPending={shape.formationPending}
    />
  );
}

/** The snapshot as it comes back when a formation change has moved `id` to a slot with `roles`. */
function withSlotRoles(id: string, roles: PlayerRole[]): MatchSnapshot {
  const moved = snapshot();
  return { ...moved, home_admitted_roles: { ...moved.home_admitted_roles, [id]: roles } };
}

function dialog(overrides: Partial<ComponentProps<typeof SubstitutionsDialog>> = {}) {
  const props: ComponentProps<typeof SubstitutionsDialog> = {
    snapshot: snapshot(),
    side: "Home",
    revision: "r1",
    conditionOf: (id) => (id === "m1" ? status("Exhausted", "low") : status("Fresh", "good")),
    moraleOf: (id) => (id === "m1" ? 41 : 70),
    shapeFailure: null,
    formationPending: false,
    numberOf: (id) => {
      const index = [...ELEVEN, ...BENCH].findIndex((p) => p.id === id);
      return index < 0 ? null : index + 1;
    },
    onSnapshot: () => undefined,
    onFormationChange: () => undefined,
    onPlayStyleChange: () => undefined,
    onClose: () => undefined,
    ...overrides,
  };
  return { ...render(<SubstitutionsDialog {...props} />), props };
}

const xi = () => screen.getByRole("group", { name: "substitutions.onThePitch" });
const bench = () => screen.getByRole("group", { name: "match.bench" });

function stageStopperForStevens() {
  fireEvent.click(within(xi()).getByRole("button", { name: /Stopper/ }));
  fireEvent.click(within(bench()).getByRole("button", { name: /Stevens/ }));
}

beforeEach(() => {
  engine.roleAfter = "Standard";
  engine.chainRoles = undefined;
  engine.byChain = {};
  engine.asked = [];
  mockedSend.mockReset();
  vi.spyOn(console, "error").mockImplementation(() => {});
});

describe("SubstitutionsDialog", () => {
  /**
   * Given the substitutions dialog on a match with no change made
   * When a starter is pressed and then a bench row
   * Then the swap is staged in the tray, in words, and nothing has been sent to the engine.
   */
  it("stages a swap in the tray without sending it", () => {
    dialog();

    stageStopperForStevens();

    expect(screen.getByText(/Stopper.*→.*Stevens/)).toBeInTheDocument();
    expect(screen.getByText(/substitutions\.stagedCount.*"count":1/)).toBeInTheDocument();
    expect(mockedSend).not.toHaveBeenCalled();
  });

  /**
   * Given a match in which a centre midfielder plays as a defensive midfielder
   * When the dialog lists the eleven
   * Then his row names the position the match has him in, not the formation's.
   */
  it("names each starter's position as the match has it", () => {
    dialog({
      snapshot: { ...snapshot(), home_slot_positions: { m2: "DefensiveMidfielder" } },
    });

    expect(within(xi()).getByRole("button", { name: /Schulz/ })).toHaveAccessibleName(
      /posAbbr\.DefensiveMidfielder/,
    );
  });

  /**
   * Given the dialog opened for a starter, with one bench player in its preview
   * When it is drawn, and then that bench player is pressed
   * Then the starter is chosen from the start, the preview holds the two and nothing is staged
   * until the press.
   */
  it("opens on the starter it was opened for", () => {
    dialog({ opensOn: { comingOffId: "d2", previewId: "b3" } });

    expect(within(xi()).getByRole("button", { name: /Stopper/ })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    const preview = screen.getByRole("region", { name: "substitutions.previewTitle" });
    expect(within(preview).getByText(/Stevens/)).toBeInTheDocument();
    expect(screen.queryByText(/Stopper.*→.*Stevens/)).not.toBeInTheDocument();

    fireEvent.click(within(bench()).getByRole("button", { name: /Stevens/ }));

    expect(screen.getByText(/Stopper.*→.*Stevens/)).toBeInTheDocument();
  });

  /** Given the dialog opened for its shape, when it is drawn, then the Shape tab is the one shown. */
  it("opens on the Shape tab when it was opened for it", () => {
    dialog({ opensOn: { tab: "shape" } });

    expect(screen.getByRole("tab", { name: "substitutions.tabShape" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
  });

  /**
   * Given a starter who has gone off injured
   * When the dialog opens, and his row and then a bench row are pressed
   * Then he is not drawn on the pitch, his row names the injury, and the swap for him is staged.
   */
  it("offers a player who went off injured to be replaced", () => {
    dialog({ snapshot: { ...snapshot(), injured_off: ["d2"] } });

    const pitch = screen.getByRole("group", { name: "substitutions.pitchLabel" });
    expect(within(pitch).queryByRole("button", { name: /Stopper/ })).not.toBeInTheDocument();
    expect(within(xi()).getByRole("button", { name: /Stopper/ })).toHaveAccessibleName(
      /match\.eventTypes\.Injury/,
    );
    stageStopperForStevens();

    expect(screen.getByText(/Stopper.*→.*Stevens/)).toBeInTheDocument();
  });

  /**
   * Given a starter who was hurt in the 30th minute and went off injured
   * When his row is pressed
   * Then the preview names the injury, and does not call it a knock he plays on with.
   */
  it("names the injury of a player who is off in the preview", () => {
    dialog({
      snapshot: {
        ...snapshot(),
        injured_off: ["d2"],
        events: [
          { minute: 30, event_type: "Injury", side: "Home", player_id: "d2" },
        ] as unknown as MatchSnapshot["events"],
      },
    });

    fireEvent.click(within(xi()).getByRole("button", { name: /Stopper/ }));

    const preview = within(screen.getByRole("region", { name: "substitutions.previewTitle" }));
    expect(preview.getByText(/match\.eventTypes\.Injury/)).toBeInTheDocument();
    expect(preview.queryByText(/substitutions\.knockAt/)).not.toBeInTheDocument();
  });

  /**
   * Given a swap staged
   * When Confirm is pressed and the engine takes it
   * Then the engine hears it, the screen hears the snapshot, and the dialog closes.
   */
  it("confirms a staged swap and closes when the engine takes it", async () => {
    const onSnapshot = vi.fn();
    const onClose = vi.fn();
    mockedSend.mockResolvedValueOnce(snapshot(1));
    dialog({ onSnapshot, onClose });
    stageStopperForStevens();

    fireEvent.click(screen.getByRole("button", { name: /substitutions\.confirmCount/ }));

    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(mockedSend).toHaveBeenCalledWith({
      Substitute: { side: "Home", player_off_id: "d2", player_on_id: "b3" },
    });
    expect(onSnapshot).toHaveBeenCalledTimes(1);
  });

  /**
   * Given two swaps staged and the engine refusing the second
   * When Confirm is pressed
   * Then the dialog stays open, says "applied 1 of 2" with the reason, and keeps the second staged.
   */
  it("stays open and says how far it got when the engine refuses a change", async () => {
    const onClose = vi.fn();
    mockedSend
      .mockResolvedValueOnce(snapshot(1))
      .mockRejectedValueOnce("be.error.liveMatch.playerNotOnBench");
    dialog({ onClose });
    stageStopperForStevens();
    fireEvent.click(within(xi()).getByRole("button", { name: /Nkosi/ }));
    fireEvent.click(within(bench()).getByRole("button", { name: /Maes/ }));

    fireEvent.click(screen.getByRole("button", { name: /substitutions\.confirmCount/ }));

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(/substitutions\.appliedOf.*"applied":1.*"total":2/);
    expect(alert).toHaveTextContent(/Player not on bench/);
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.getByText(/Nkosi.*→.*Maes/)).toBeInTheDocument();
  });

  /**
   * Given a swap staged
   * When the close button is pressed
   * Then the dialog asks what to do and does not close; Keep editing puts the prompt away.
   */
  it("asks before closing with a change staged, and Keep editing stays", () => {
    const onClose = vi.fn();
    dialog({ onClose });
    stageStopperForStevens();

    fireEvent.click(screen.getByRole("button", { name: "common.close" }));

    expect(screen.getByRole("alertdialog")).toHaveTextContent(/substitutions\.leaveTitle/);
    expect(onClose).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "substitutions.keepEditing" }));
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
    expect(screen.getByText(/Stopper.*→.*Stevens/)).toBeInTheDocument();
    // The prompt took the focus with it; it goes to the tray's first control, not the page body.
    expect(screen.getByRole("button", { name: "substitutions.discardAll" })).toHaveFocus();
  });

  /**
   * Given a swap staged and Escape pressed
   * When Discard is chosen
   * Then the dialog closes and nothing was sent.
   */
  it("treats Escape like the close button and Discard sends nothing", () => {
    const onClose = vi.fn();
    dialog({ onClose });
    stageStopperForStevens();

    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    expect(onClose).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "substitutions.discard" }));

    expect(onClose).toHaveBeenCalledTimes(1);
    expect(mockedSend).not.toHaveBeenCalled();
  });

  /**
   * Given a swap staged and the close button pressed
   * When Confirm and close is chosen
   * Then the swap is sent and then the dialog closes.
   */
  it("sends the plan and then closes on Confirm and close", async () => {
    const onClose = vi.fn();
    mockedSend.mockResolvedValueOnce(snapshot(1));
    dialog({ onClose });
    stageStopperForStevens();
    fireEvent.click(screen.getByRole("button", { name: "common.close" }));

    fireEvent.click(screen.getByRole("button", { name: "substitutions.confirmAndClose" }));

    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(mockedSend).toHaveBeenCalledTimes(1);
  });

  /**
   * Given nothing staged
   * When the close button is pressed
   * Then the dialog closes at once.
   */
  it("closes at once when nothing is staged", () => {
    const onClose = vi.fn();
    dialog({ onClose });

    fireEvent.click(screen.getByRole("button", { name: "common.close" }));

    expect(onClose).toHaveBeenCalledTimes(1);
  });

  /**
   * Given a swap staged
   * When Ctrl+Enter is pressed in the dialog
   * Then the plan is confirmed.
   */
  it("confirms from the keyboard with Ctrl+Enter", async () => {
    mockedSend.mockResolvedValueOnce(snapshot(1));
    dialog();
    stageStopperForStevens();

    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Enter", ctrlKey: true });

    await waitFor(() => expect(mockedSend).toHaveBeenCalledTimes(1));
  });

  /**
   * Given a starter pressed on the pitch
   * When the table is looked at
   * Then the same player is the pressed row: the pitch and the table share one selection.
   */
  it("shares one selection between the pitch and the table", () => {
    dialog();

    const pitch = screen.getByRole("group", { name: "substitutions.pitchLabel" });
    fireEvent.click(within(pitch).getByRole("button", { name: /Booked/ }));

    const pressed = screen
      .getAllByRole("button", { pressed: true })
      .map((button) => button.getAttribute("aria-label"));
    expect(pressed).toHaveLength(2);
    expect(pressed.every((label) => label?.includes("Booked"))).toBe(true);
  });

  /**
   * Given a swap staged, and another starter chosen with a bench player under the pointer
   * When the engine is asked what the substitutes would have
   * Then it is asked once, for the staged swap and the previewed one in that order, so the second
   *      meets the state the first leaves; and each line shows the role of its own place in the chain.
   */
  it("asks for the staged swaps and the previewed one as one ordered chain", async () => {
    engine.chainRoles = ["SweeperKeeper", "Stopper"];
    dialog();
    stageStopperForStevens();
    fireEvent.click(within(xi()).getByRole("button", { name: /Nkosi/ }));

    fireEvent.mouseEnter(within(bench()).getByRole("button", { name: /Maes/ }));

    const preview = screen.getByRole("region", { name: "substitutions.previewTitle" });
    await waitFor(() => expect(preview).toHaveTextContent(/tactics\.playerRoles\.Stopper/));
    expect(engine.asked[engine.asked.length - 1]).toEqual([
      ["d2", "b3"],
      ["f2", "b2"],
    ]);
    expect(screen.getByText(/Stopper.*→.*Stevens/).closest("li")).toHaveTextContent(
      /tactics\.playerRoles\.SweeperKeeper/,
    );
  });

  /**
   * Given two swaps staged, and the first starter chosen again with another bench player under
   * the pointer (a replacement for the first swap)
   * When the engine answers the staged plan and the hypothetical one differently
   * Then the tray keeps the roles of the plan as staged, and only the preview shows the
   *      hypothetical one: a preview never changes a line of the tray.
   */
  it("keeps the tray on the staged plan while a replacement of an earlier swap is previewed", async () => {
    engine.byChain = {
      "d2>b3|f2>b2": ["SweeperKeeper", "Standard"],
      "d2>b1|f2>b2": ["BallPlayingKeeper", "Stopper"],
    };
    dialog();
    stageStopperForStevens();
    fireEvent.click(within(xi()).getByRole("button", { name: /Nkosi/ }));
    fireEvent.click(within(bench()).getByRole("button", { name: /Maes/ }));
    fireEvent.click(within(xi()).getByRole("button", { name: /Stopper/ }));

    fireEvent.mouseEnter(within(bench()).getByRole("button", { name: /Barbosa/ }));

    const preview = screen.getByRole("region", { name: "substitutions.previewTitle" });
    await waitFor(() =>
      expect(preview).toHaveTextContent(/tactics\.playerRoles\.BallPlayingKeeper/),
    );
    const first = screen.getByText(/Stopper.*→.*Stevens/).closest("li");
    const second = screen.getByText(/Nkosi.*→.*Maes/).closest("li");
    expect(first).toHaveTextContent(/tactics\.playerRoles\.SweeperKeeper/);
    expect(first).not.toHaveTextContent(/BallPlayingKeeper/);
    expect(second).toHaveTextContent(/tactics\.playerRoles\.Standard/);
    expect(second).not.toHaveTextContent(/tactics\.playerRoles\.Stopper/);
  });

  /**
   * Given a midfielder chosen to come off and the engine saying a bench player would keep Standard
   * When the player is looked at on the bench
   * Then the preview says the engine's role, and that a goalkeeper is on another line; a
   *      midfielder is not.
   */
  it("shows the engine's role and the line in the preview", async () => {
    dialog();
    fireEvent.click(within(xi()).getByRole("button", { name: /Winger/ }));

    fireEvent.mouseEnter(within(bench()).getByRole("button", { name: /Barbosa/ }));

    const preview = screen.getByRole("region", { name: "substitutions.previewTitle" });
    await waitFor(() =>
      expect(preview).toHaveTextContent(/substitutions\.otherLine.*substitutions\.roleOnComingOn/),
    );
    expect(engine.asked.flat()).toContainEqual(["m1", "b1"]);
    fireEvent.mouseEnter(within(bench()).getByRole("button", { name: /Stevens/ }));
    await waitFor(() => expect(preview).toHaveTextContent(/Stevens/));
    expect(preview).not.toHaveTextContent("substitutions.otherLine");
  });

  /**
   * Given a starter chosen to come off, with a card, and a bench player under the pointer
   * When the preview is drawn
   * Then it shows each one's condition, overall, morale, card and knock, so the manager sees what
   *      the swap trades before pressing.
   */
  it("shows condition, overall, morale and cards for both players in the preview", () => {
    dialog({
      snapshot: {
        ...snapshot(),
        events: [{ event_type: "Injury", minute: 52, player_id: "d3" }],
      } as unknown as MatchSnapshot,
    });
    fireEvent.click(within(xi()).getByRole("button", { name: /Booked/ }));

    fireEvent.mouseEnter(within(bench()).getByRole("button", { name: /Stevens/ }));

    const preview = screen.getByRole("region", { name: "substitutions.previewTitle" });
    expect(preview).toHaveTextContent(/Booked/);
    const moraleFacts = within(preview).getAllByTitle(/70.*Poor/);
    expect(moraleFacts).toHaveLength(2);
    for (const fact of moraleFacts) {
      expect(fact.textContent).toBe(fact.title);
      expect(fact).toHaveAccessibleName(fact.title);
    }
    expect(preview).toHaveTextContent("match.eventTypes.YellowCard");
    expect(preview).toHaveTextContent(/substitutions\.knockAt.*"minute":52/);
    expect(preview).toHaveTextContent(/substitutions\.moraleValue.*"value":70/);
    expect(preview).toHaveTextContent(/common\.overallRating.*"value":76/);
    expect(preview).toHaveTextContent(/Stevens/);
    expect(preview).toHaveTextContent(/common\.overallRating.*"value":74/);
  });

  /**
   * Given every substitution used
   * When the dialog is drawn
   * Then no bench row can be pressed, and the bench says no substitution is left.
   */
  it("shuts the bench and says so after the last substitution", () => {
    dialog({ snapshot: snapshot(5) });

    for (const row of within(bench()).getAllByRole("button")) expect(row).toBeDisabled();
    expect(screen.getByText("substitutions.noSubsLeft")).toBeInTheDocument();
  });

  /**
   * Given every substitution used
   * When the Shape tab is opened and a play style chosen
   * Then it still changes at once, and the tab says so.
   */
  it("changes the play style at once on the Shape tab after the last substitution", () => {
    const onPlayStyleChange = vi.fn();
    dialog({ snapshot: snapshot(5), onPlayStyleChange });

    fireEvent.click(screen.getByRole("tab", { name: "substitutions.tabShape" }));
    fireEvent.click(screen.getByRole("radio", { name: "common.playStyles.Attacking" }));

    expect(onPlayStyleChange).toHaveBeenCalledWith("Attacking");
    expect(screen.getByText("substitutions.appliesNow")).toBeInTheDocument();
  });

  /**
   * Given the Shape tab
   * When another formation is chosen
   * Then the formation change is asked for at once.
   */
  it("changes the formation at once on the Shape tab", () => {
    const onFormationChange = vi.fn();
    dialog({ onFormationChange });
    fireEvent.click(screen.getByRole("tab", { name: "substitutions.tabShape" }));

    fireEvent.click(screen.getByRole("combobox", { name: "tactics.formation" }));
    fireEvent.click(screen.getByRole("option", { name: "4-3-3" }));

    expect(onFormationChange).toHaveBeenCalledWith("4-3-3");
  });

  /**
   * Given a full-back and a centre-back whose slots admit different roles
   * When the Shape tab's role selects are opened
   * Then each offers the roles of his own slot: the full-back is not offered the centre-back's
   *      Stopper that the defender line he plays in would suggest.
   */
  it("offers each starter on the Shape tab only the roles his slot admits", () => {
    dialog();
    fireEvent.click(screen.getByRole("tab", { name: "substitutions.tabShape" }));

    fireEvent.click(screen.getByRole("combobox", { name: /match\.roleFor.*Fullback/ }));

    expect(screen.getAllByRole("option").map((option) => option.textContent)).toEqual([
      "tactics.playerRoles.Standard",
      "tactics.playerRoles.AttackingFB",
    ]);
  });

  /**
   * Given the full-back chosen on the Players tab
   * When the preview's role select is opened
   * Then it offers the same roles of his slot.
   */
  it("offers the chosen starter in the preview only the roles his slot admits", () => {
    dialog();
    fireEvent.click(within(xi()).getByRole("button", { name: /Fullback/ }));

    fireEvent.click(screen.getByRole("combobox", { name: /match\.roleFor.*Fullback/ }));

    expect(screen.getAllByRole("option").map((option) => option.textContent)).toEqual([
      "tactics.playerRoles.Standard",
      "tactics.playerRoles.AttackingFB",
    ]);
  });

  /**
   * Given the full-back chosen, with the preview's role select offering his slot's roles
   * When a formation change moves him to a slot that admits others (the engine's new snapshot)
   * Then the preview and the Shape tab both offer the new slot's roles.
   */
  it("offers the new slot's roles after a formation change, in the preview and the Shape tab", () => {
    const { rerender, props } = dialog();
    const fullback = () => screen.getByRole("combobox", { name: /match\.roleFor.*Fullback/ });
    const offered = () => {
      fireEvent.click(fullback());
      const names = screen.getAllByRole("option").map((option) => option.textContent);
      fireEvent.click(fullback());
      return names;
    };
    fireEvent.click(within(xi()).getByRole("button", { name: /Fullback/ }));
    expect(offered()).toEqual(["tactics.playerRoles.Standard", "tactics.playerRoles.AttackingFB"]);

    rerender(
      <SubstitutionsDialog {...props} snapshot={withSlotRoles("d1", ["Standard", "Stopper"])} />,
    );

    const moved = ["tactics.playerRoles.Standard", "tactics.playerRoles.Stopper"];
    expect(offered()).toEqual(moved);
    fireEvent.click(screen.getByRole("tab", { name: "substitutions.tabShape" }));
    expect(offered()).toEqual(moved);
  });

  /**
   * Given a role staged for the full-back, and a formation change that moves him to a slot that
   * does not admit it (the engine's answer fed back as the new snapshot)
   * When another swap is staged and everything confirmed
   * Then the stale role is gone from the tray and the select, and only the swap is sent: a role
   *      the engine would refuse cannot stop the plan behind it.
   */
  it("drops a staged role a formation change made invalid, and sends the rest", async () => {
    mockedSend.mockResolvedValue(snapshot(1));
    const { rerender, props } = dialog();
    fireEvent.click(screen.getByRole("tab", { name: "substitutions.tabShape" }));
    fireEvent.click(screen.getByRole("combobox", { name: /match\.roleFor.*Fullback/ }));
    fireEvent.click(screen.getByRole("option", { name: "tactics.playerRoles.AttackingFB" }));
    expect(screen.getByText(/Fullback:.*→/)).toBeInTheDocument();

    rerender(
      <SubstitutionsDialog {...props} snapshot={withSlotRoles("d1", ["Standard", "Stopper"])} />,
    );

    expect(screen.queryByText(/Fullback:.*→/)).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("combobox", { name: /match\.roleFor.*Fullback/ }));
    expect(screen.getAllByRole("option").map((option) => option.textContent)).toEqual([
      "tactics.playerRoles.Standard",
      "tactics.playerRoles.Stopper",
    ]);
    fireEvent.click(screen.getByRole("combobox", { name: /match\.roleFor.*Fullback/ }));
    fireEvent.click(screen.getByRole("tab", { name: "substitutions.tabPlayers" }));
    stageStopperForStevens();
    fireEvent.click(screen.getByRole("button", { name: /substitutions\.confirmCount/ }));

    await waitFor(() => expect(mockedSend).toHaveBeenCalledTimes(1));
    expect(mockedSend).toHaveBeenCalledWith({
      Substitute: { side: "Home", player_off_id: "d2", player_on_id: "b3" },
    });
  });

  /**
   * Given a role staged for the full-back and a formation change that has not been answered yet
   * When the manager stages a swap and tries to confirm, with the button and the shortcut
   * Then nothing is sent behind the formation; once the engine answers that the full-back's new
   *      slot refuses the role, confirming sends the swap alone.
   */
  it("holds confirmation until a pending formation change is answered", async () => {
    let answerFormation: (next: MatchSnapshot) => void = () => undefined;
    mockedSend.mockImplementationOnce(
      () => new Promise<MatchSnapshot>((resolve) => (answerFormation = resolve)),
    );
    mockedSend.mockResolvedValue(snapshot(1));
    const { props, unmount } = dialog();
    unmount();
    render(<MatchHost {...props} />);
    fireEvent.click(screen.getByRole("tab", { name: "substitutions.tabShape" }));
    fireEvent.click(screen.getByRole("combobox", { name: /match\.roleFor.*Fullback/ }));
    fireEvent.click(screen.getByRole("option", { name: "tactics.playerRoles.AttackingFB" }));
    fireEvent.click(screen.getByRole("combobox", { name: "tactics.formation" }));
    fireEvent.click(screen.getByRole("option", { name: "5-3-2" }));
    await waitFor(() => expect(mockedSend).toHaveBeenCalledTimes(1));
    fireEvent.click(screen.getByRole("tab", { name: "substitutions.tabPlayers" }));
    stageStopperForStevens();
    const confirm = () => screen.getByRole("button", { name: /substitutions\.confirmCount/ });

    expect(confirm()).toBeDisabled();
    fireEvent.keyDown(window, { key: "Enter", ctrlKey: true });
    expect(mockedSend).toHaveBeenCalledTimes(1);

    await act(async () => answerFormation(withSlotRoles("d1", ["Standard", "Stopper"])));
    fireEvent.click(confirm());

    await waitFor(() => expect(mockedSend).toHaveBeenCalledTimes(2));
    expect(mockedSend).toHaveBeenLastCalledWith({
      Substitute: { side: "Home", player_off_id: "d2", player_on_id: "b3" },
    });
  });

  /**
   * Given a role chosen for a starter on the Shape tab
   * When it is chosen
   * Then it is staged in the tray and nothing is sent until Confirm.
   */
  it("stages a role chosen on the Shape tab and sends nothing yet", () => {
    dialog();
    fireEvent.click(screen.getByRole("tab", { name: "substitutions.tabShape" }));

    fireEvent.click(screen.getByRole("combobox", { name: /match\.roleFor.*Stopper/ }));
    fireEvent.click(screen.getByRole("option", { name: "tactics.playerRoles.Stopper" }));

    expect(screen.getByText(/Stopper:.*→/)).toBeInTheDocument();
    expect(mockedSend).not.toHaveBeenCalled();
  });

  /**
   * Given a swap staged and the dialog asked to close
   * When the backdrop is pressed
   * Then it asks what to do instead of closing, as Escape does.
   */
  it("asks before closing when the backdrop is pressed with a change staged", () => {
    const onClose = vi.fn();
    dialog({ onClose });
    stageStopperForStevens();
    const backdrop = screen.getByTestId("dialog-backdrop");

    fireEvent.mouseDown(backdrop);
    fireEvent.click(backdrop);

    expect(screen.getByRole("alertdialog")).toBeInTheDocument();
    expect(onClose).not.toHaveBeenCalled();
  });

  /**
   * Given a confirmation in flight from the leave prompt
   * When Discard and then Escape are tried
   * Then the dialog does not close: the changes are being sent, and closing would not stop them.
   */
  it("cannot be discarded or escaped while a confirmation is in flight", () => {
    const onClose = vi.fn();
    mockedSend.mockReturnValue(new Promise(() => undefined));
    dialog({ onClose });
    stageStopperForStevens();
    fireEvent.click(screen.getByRole("button", { name: "common.close" }));
    fireEvent.click(screen.getByRole("button", { name: "substitutions.confirmAndClose" }));

    fireEvent.click(screen.getByRole("button", { name: "substitutions.discard" }));
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    fireEvent.click(screen.getByRole("button", { name: "common.close" }));

    expect(onClose).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "common.close" })).toBeDisabled();
  });

  /**
   * Given a swap sent for confirmation and not yet answered
   * When another starter is chosen and the bench and the role selects are looked at
   * Then the bench cannot be pressed and no role can be chosen, so nothing staged now is lost
   *      when the answer replaces the plan.
   */
  it("cannot stage a change while a confirmation is in flight", () => {
    mockedSend.mockReturnValue(new Promise(() => undefined));
    dialog();
    stageStopperForStevens();
    fireEvent.click(screen.getByRole("button", { name: /substitutions\.confirmCount/ }));

    fireEvent.click(within(xi()).getByRole("button", { name: /Nkosi/ }));

    for (const row of within(bench()).getAllByRole("button")) expect(row).toBeDisabled();
    expect(screen.getByRole("combobox", { name: /match\.roleFor.*Nkosi/ })).toBeDisabled();
    fireEvent.click(screen.getByRole("tab", { name: "substitutions.tabShape" }));
    for (const select of screen.getAllByRole("combobox", { name: /match\.roleFor/ })) {
      expect(select).toBeDisabled();
    }
  });

  /**
   * Given a swap sent for confirmation and not yet answered
   * When the Shape tab is looked at
   * Then the formation and the play style cannot be changed either: a formation that moved a
   *      starter would make the engine refuse a role already staged for him.
   */
  it("cannot change the formation or the play style while a confirmation is in flight", () => {
    const onFormationChange = vi.fn();
    const onPlayStyleChange = vi.fn();
    mockedSend.mockReturnValue(new Promise(() => undefined));
    dialog({ onFormationChange, onPlayStyleChange });
    stageStopperForStevens();
    fireEvent.click(screen.getByRole("button", { name: /substitutions\.confirmCount/ }));
    fireEvent.click(screen.getByRole("tab", { name: "substitutions.tabShape" }));

    expect(screen.getByRole("combobox", { name: "tactics.formation" })).toBeDisabled();
    for (const radio of screen.getAllByRole("radio")) expect(radio).toBeDisabled();
    fireEvent.click(screen.getByRole("radio", { name: "common.playStyles.Attacking" }));
    expect(onPlayStyleChange).not.toHaveBeenCalled();
    expect(onFormationChange).not.toHaveBeenCalled();
  });

  /**
   * Given a swap staged and its line in the tray
   * When Delete is pressed on the line's remove button
   * Then the line is taken back.
   */
  it("takes a staged line back on Delete", () => {
    dialog();
    stageStopperForStevens();

    fireEvent.keyDown(screen.getByRole("button", { name: /substitutions\.removeChange/ }), {
      key: "Delete",
    });

    expect(screen.queryByText(/Stopper.*→.*Stevens/)).not.toBeInTheDocument();
  });

  /**
   * Given two swaps staged and the engine taking the first and refusing the second
   * When Confirm is pressed
   * Then nobody stays selected: the starter just taken off is no longer on the pitch.
   */
  it("lets go of the selection after a confirmation", async () => {
    mockedSend
      .mockResolvedValueOnce(snapshot(1))
      .mockRejectedValueOnce("be.error.liveMatch.playerNotOnBench");
    dialog();
    stageStopperForStevens();
    fireEvent.click(within(xi()).getByRole("button", { name: /Nkosi/ }));
    fireEvent.click(within(bench()).getByRole("button", { name: /Maes/ }));
    fireEvent.click(within(xi()).getByRole("button", { name: /Stopper/ }));

    fireEvent.click(screen.getByRole("button", { name: /substitutions\.confirmCount/ }));

    await screen.findByRole("alert");
    expect(within(xi()).queryAllByRole("button", { pressed: true })).toHaveLength(0);
    expect(
      within(screen.getByRole("group", { name: "substitutions.pitchLabel" })).queryAllByRole(
        "button",
        { pressed: true },
      ),
    ).toHaveLength(0);
    expect(
      screen.queryByRole("region", { name: "substitutions.previewTitle" }),
    ).not.toBeInTheDocument();
  });

  /**
   * Given a swap staged by pressing a bench row
   * When the staging is done
   * Then focus is on the starter's row, not lost with the bench rows that just shut.
   */
  it("moves focus to the starter's row after staging a swap", () => {
    dialog();

    stageStopperForStevens();

    expect(within(xi()).getByRole("button", { name: /Stopper/ })).toHaveFocus();
  });

  /**
   * Given a formation change the engine refused
   * When the Shape tab is open
   * Then the refusal is shown there as text, and the Players tab does not carry it.
   */
  it("shows a refused formation or play style change on the Shape tab", () => {
    dialog({ shapeFailure: "be.error.noActiveLiveMatch" });
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("tab", { name: "substitutions.tabShape" }));

    expect(screen.getByRole("alert")).toHaveTextContent("match.shapeNotChanged");
    // The reason the dialog was given reaches the sentence, resolved, not the raw key.
    expect(screen.getByRole("alert")).toHaveTextContent('"reason":"No active live match"');
  });
});
