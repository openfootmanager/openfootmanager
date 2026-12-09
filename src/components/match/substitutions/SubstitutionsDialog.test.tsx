import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { ComponentProps } from "react";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

import { i18nReady } from "../../../i18n";
import type { ConditionStatus } from "../../../store/types";
import { sendMatchCommand } from "../matchCommands";
import type { EnginePlayerData, MatchSnapshot } from "../types";
import { SubstitutionsDialog } from "./SubstitutionsDialog";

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
    home_subs_made: subsMade,
    max_subs: 5,
    home_yellows: { d3: 1 },
    away_yellows: {},
    sent_off: [],
    substitutions: [],
    events: [],
  } as unknown as MatchSnapshot;
}

const status = (band: string, tone: ConditionStatus["tone"]): ConditionStatus => ({
  band: band as ConditionStatus["band"],
  label_key: `be.condition.${band.toLowerCase()}`,
  tone,
});

function dialog(overrides: Partial<ComponentProps<typeof SubstitutionsDialog>> = {}) {
  const props: ComponentProps<typeof SubstitutionsDialog> = {
    snapshot: snapshot(),
    side: "Home",
    conditionOf: (id) => (id === "m1" ? status("Exhausted", "low") : status("Fresh", "good")),
    numberOf: (id) => {
      const index = [...ELEVEN, ...BENCH].findIndex((p) => p.id === id);
      return index < 0 ? null : index + 1;
    },
    onSnapshot: () => undefined,
    onFormationChange: () => undefined,
    onPlayStyleChange: () => undefined,
    shapeFailure: null,
    onClose: () => undefined,
    ...overrides,
  };
  return render(<SubstitutionsDialog {...props} />);
}

const xi = () => screen.getByRole("group", { name: "substitutions.onThePitch" });
const bench = () => screen.getByRole("group", { name: "match.bench" });

function stageStopperForStevens() {
  fireEvent.click(within(xi()).getByRole("button", { name: /Stopper/ }));
  fireEvent.click(within(bench()).getByRole("button", { name: /Stevens/ }));
}

beforeEach(() => {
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

    expect(screen.getByRole("alert")).toHaveTextContent(/substitutions\.leaveTitle/);
    expect(onClose).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "substitutions.keepEditing" }));
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(screen.getByText(/Stopper.*→.*Stevens/)).toBeInTheDocument();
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
   * Given a midfielder chosen to come off
   * When a goalkeeper and then a midfielder are looked at on the bench
   * Then the preview says a goalkeeper in his place resets the role, and a midfielder keeps it.
   */
  it("says in the preview whether the role stays or resets", () => {
    dialog();
    fireEvent.click(within(xi()).getByRole("button", { name: /Winger/ }));

    fireEvent.mouseEnter(within(bench()).getByRole("button", { name: /Barbosa/ }));
    expect(screen.getByText("substitutions.lineResets")).toBeInTheDocument();

    fireEvent.mouseEnter(within(bench()).getByRole("button", { name: /Stevens/ }));
    expect(screen.getByText("substitutions.lineStays")).toBeInTheDocument();
  });

  /**
   * Given every substitution used
   * When the dialog is drawn
   * Then the bench cannot be pressed and says no substitution is left, while the Shape tab still
   *      changes the formation and the play style at once.
   */
  it("keeps the Shape tab working after the last substitution", () => {
    const onFormationChange = vi.fn();
    const onPlayStyleChange = vi.fn();
    dialog({ snapshot: snapshot(5), onFormationChange, onPlayStyleChange });

    for (const row of within(bench()).getAllByRole("button")) expect(row).toBeDisabled();
    expect(screen.getByText("substitutions.noSubsLeft")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("tab", { name: "substitutions.tabShape" }));
    fireEvent.click(screen.getByRole("radio", { name: "common.playStyles.Attacking" }));

    expect(onPlayStyleChange).toHaveBeenCalledWith("Attacking");
    expect(screen.getByText("substitutions.appliesNow")).toBeInTheDocument();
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
  });
});
