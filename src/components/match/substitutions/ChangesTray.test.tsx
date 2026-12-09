import { fireEvent, render, screen } from "@testing-library/react";
import type { ComponentProps } from "react";
import { beforeAll, describe, expect, it, vi } from "vitest";

import { i18nReady } from "../../../i18n";
import { ChangesTray } from "./ChangesTray";
import type { StagedChange } from "./stagedChanges";

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) =>
      options ? `${key} ${JSON.stringify(options)}` : key,
  }),
}));

beforeAll(async () => {
  await i18nReady;
});

const SWAP: StagedChange = { kind: "swap", offId: "a", onId: "x" };
const ROLE: StagedChange = { kind: "role", playerId: "b", role: "Stopper" };

const lines = [
  { change: SWAP, text: "#10 Maes → #16 Stevens", facts: "Exhausted 33 → Fresh 100 · same line" },
  { change: ROLE, text: "#5 Simon: Standard → Stopper", facts: "" },
];

function tray(overrides: Partial<ComponentProps<typeof ChangesTray>> = {}) {
  const props: ComponentProps<typeof ChangesTray> = {
    lines,
    substitutionsLeft: 3,
    outcome: null,
    busy: false,
    leaving: false,
    onUnstage: () => undefined,
    onConfirm: () => undefined,
    onDiscardAll: () => undefined,
    onLeaveConfirm: () => undefined,
    onLeaveDiscard: () => undefined,
    onLeaveKeep: () => undefined,
    ...overrides,
  };
  return render(<ChangesTray {...props} />);
}

describe("ChangesTray", () => {
  /**
   * Given a swap and a role staged, and three substitutions left after them
   * When the tray is drawn
   * Then each change is a line with its facts, and the counts are said.
   */
  it("lists each staged change with its facts and the counts", () => {
    tray();

    expect(screen.getByText("#10 Maes → #16 Stevens")).toBeInTheDocument();
    expect(screen.getByText("Exhausted 33 → Fresh 100 · same line")).toBeInTheDocument();
    expect(screen.getByText("#5 Simon: Standard → Stopper")).toBeInTheDocument();
    expect(screen.getByText(/substitutions\.stagedCount.*"count":2/)).toBeInTheDocument();
    expect(screen.getByText(/substitutions\.leftAfter.*"count":3/)).toBeInTheDocument();
  });

  /**
   * Given a staged change
   * When its remove button is pressed
   * Then the screen is told which change to take back.
   */
  it("takes a change back from its own button", () => {
    const onUnstage = vi.fn();
    tray({ onUnstage });

    fireEvent.click(screen.getAllByRole("button", { name: "substitutions.removeChange" })[0]);

    expect(onUnstage).toHaveBeenCalledWith(SWAP);
  });

  /**
   * Given staged changes
   * When Confirm and Discard all are pressed
   * Then each is reported, and Confirm names how many it will send.
   */
  it("confirms and discards", () => {
    const onConfirm = vi.fn();
    const onDiscardAll = vi.fn();
    tray({ onConfirm, onDiscardAll });

    fireEvent.click(screen.getByRole("button", { name: /substitutions\.confirmCount.*"count":2/ }));
    fireEvent.click(screen.getByRole("button", { name: "substitutions.discardAll" }));

    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(onDiscardAll).toHaveBeenCalledTimes(1);
  });

  /**
   * Given nothing staged
   * When the tray is drawn
   * Then it says so, and there is nothing to confirm or discard.
   */
  it("says there is nothing staged and offers nothing to confirm", () => {
    tray({ lines: [] });

    expect(screen.getByText("substitutions.nothingStaged")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /substitutions\.confirmCount/ })).toBeDisabled();
    expect(screen.getByRole("button", { name: "substitutions.discardAll" })).toBeDisabled();
  });

  /**
   * Given the engine took one change and refused the next, with its reason
   * When the tray is drawn
   * Then an alert says "applied 1 of 3" and why, and the refused change is still listed.
   */
  it("says how far a confirmation got and why it stopped", () => {
    tray({
      outcome: {
        appliedCount: 1,
        total: 3,
        remaining: [SWAP, ROLE],
        refused: { change: SWAP, reason: "be.error.liveMatch.playerNotOnBench" },
      },
    });

    const alert = screen.getByRole("alert");
    expect(alert).toHaveTextContent(/substitutions\.appliedOf.*"applied":1.*"total":3/);
    expect(alert).toHaveTextContent(/Player not on bench/);
    expect(screen.getByText("#10 Maes → #16 Stevens")).toBeInTheDocument();
  });

  /**
   * Given a confirmation in flight
   * When the tray is drawn
   * Then nothing can be confirmed or discarded until it answers.
   */
  it("cannot be confirmed twice while a confirmation is in flight", () => {
    tray({ busy: true });

    expect(screen.getByRole("button", { name: /substitutions\.confirmCount/ })).toBeDisabled();
    expect(screen.getByRole("button", { name: "substitutions.discardAll" })).toBeDisabled();
  });

  /**
   * Given the manager is leaving with changes staged
   * When the tray is drawn
   * Then it asks what to do with them, with the three answers, and no Confirm / Discard all pair.
   */
  it("asks what to do with staged changes when leaving", () => {
    const onLeaveConfirm = vi.fn();
    const onLeaveDiscard = vi.fn();
    const onLeaveKeep = vi.fn();
    tray({ leaving: true, onLeaveConfirm, onLeaveDiscard, onLeaveKeep });

    expect(screen.getByRole("alert")).toHaveTextContent(/substitutions\.leaveTitle.*"count":2/);
    fireEvent.click(screen.getByRole("button", { name: "substitutions.confirmAndClose" }));
    fireEvent.click(screen.getByRole("button", { name: "substitutions.discard" }));
    fireEvent.click(screen.getByRole("button", { name: "substitutions.keepEditing" }));

    expect(onLeaveConfirm).toHaveBeenCalledTimes(1);
    expect(onLeaveDiscard).toHaveBeenCalledTimes(1);
    expect(onLeaveKeep).toHaveBeenCalledTimes(1);
    expect(
      screen.queryByRole("button", { name: "substitutions.discardAll" }),
    ).not.toBeInTheDocument();
  });
});
