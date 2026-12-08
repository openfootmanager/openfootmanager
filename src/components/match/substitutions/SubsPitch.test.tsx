import { fireEvent, render, screen } from "@testing-library/react";
import type { ComponentProps } from "react";
import { beforeAll, describe, expect, it, vi } from "vitest";

import { i18nReady } from "../../../i18n";
import type { ConditionStatus } from "../../../store/types";
import type { EnginePlayerData } from "../types";
import { SubsPitch } from "./SubsPitch";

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

const LINES = [
  ["GK", "Goalkeeper"],
  ["D1", "Defender"],
  ["D2", "Defender"],
  ["D3", "Defender"],
  ["D4", "Defender"],
  ["M1", "Midfielder"],
  ["M2", "Midfielder"],
  ["M3", "Midfielder"],
  ["M4", "Midfielder"],
  ["F1", "Forward"],
  ["F2", "Forward"],
] as const;

const eleven = (): EnginePlayerData[] =>
  LINES.map(([id, position]) => ({ id, name: `Name ${id}`, position }) as EnginePlayerData);

const TONES: Record<string, ConditionStatus> = {
  fresh: { band: "Fresh", label_key: "be.condition.fresh", tone: "good" },
  tired: { band: "Exhausted", label_key: "be.condition.exhausted", tone: "low" },
};

function pitch(overrides: Partial<ComponentProps<typeof SubsPitch>> = {}) {
  const props: ComponentProps<typeof SubsPitch> = {
    formation: "4-4-2",
    players: eleven(),
    sentOff: [],
    conditionOf: (id) => (id === "M1" ? TONES.tired : TONES.fresh),
    yellows: {},
    knocks: {},
    numberOf: (id) => LINES.findIndex(([lineId]) => lineId === id) + 1,
    comingOn: {},
    selectedId: null,
    onSelect: () => undefined,
    ...overrides,
  };
  return render(<SubsPitch {...props} />);
}

describe("SubsPitch", () => {
  /**
   * Given the eleven of a 4-4-2
   * When the pitch is drawn
   * Then each player is one button, named by his name, in a labelled group.
   */
  it("draws each of the eleven as a button in a labelled group", () => {
    pitch();

    expect(screen.getByRole("group", { name: "substitutions.pitchLabel" })).toBeInTheDocument();
    expect(screen.getAllByRole("button")).toHaveLength(11);
    expect(screen.getByRole("button", { name: /Name D2/ })).toBeInTheDocument();
  });

  /**
   * Given one of the eleven has been sent off
   * When the pitch is drawn
   * Then he is not on it.
   */
  it("leaves a sent-off player off the pitch", () => {
    pitch({ sentOff: ["F2"] });

    expect(screen.getAllByRole("button")).toHaveLength(10);
    expect(screen.queryByRole("button", { name: /Name F2/ })).not.toBeInTheDocument();
  });

  /**
   * Given a fresh player and an exhausted one, by the backend's tones
   * When the pitch is drawn
   * Then each ring is painted in his own tone: the screen compares no number.
   */
  it("rings each token in the tone the backend gave his condition", () => {
    pitch();

    expect(screen.getByRole("button", { name: /Name M1/ }).firstElementChild).toHaveClass(
      "border-tone-low-solid",
    );
    expect(screen.getByRole("button", { name: /Name D1/ }).firstElementChild).toHaveClass(
      "border-tone-good-solid",
    );
  });

  /**
   * Given a player whose condition the backend has not given yet
   * When the pitch is drawn
   * Then his ring is neutral: no tone is guessed.
   */
  it("keeps a ring neutral until the backend's condition arrives", () => {
    pitch({ conditionOf: () => undefined });

    const ring = screen.getByRole("button", { name: /Name D1/ }).firstElementChild;
    expect(ring).toHaveClass("border-line-strong");
    expect(ring?.className).not.toMatch(/border-tone-/);
  });

  /**
   * Given a booked player and a player who took a knock at 49'
   * When the pitch is drawn
   * Then each carries his mark, and the mark is in his accessible name too.
   */
  it("marks a card and a knock, in the name as well as on the token", () => {
    pitch({ yellows: { D2: 1 }, knocks: { M1: 49 } });

    expect(
      screen.getByRole("button", { name: /Name D2.*match\.eventTypes\.YellowCard/ }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: /Name M1.*substitutions\.knockAt.*49/ }),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Name D1/ }).getAttribute("aria-label")).not.toMatch(
      /YellowCard|knockAt/,
    );
  });

  /**
   * Given a starter lined up to come off for a bench player
   * When the pitch is drawn
   * Then his token shows who replaces him.
   */
  it("shows who a starter lined up to come off is replaced by", () => {
    pitch({ comingOn: { M2: { name: "Stevens", number: 16 } } });

    expect(screen.getByText("→ #16")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: /Name M2.*substitutions\.replacedBy.*Stevens/ }),
    ).toBeInTheDocument();
  });

  /**
   * Given a selected player
   * When the pitch is drawn and another token is pressed
   * Then the selected one is pressed, and the screen is told which one was chosen.
   */
  it("shows the selection and reports a press", () => {
    const onSelect = vi.fn();
    pitch({ selectedId: "D3", onSelect });

    expect(screen.getByRole("button", { name: /Name D3/ })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("button", { name: /Name D1/ })).toHaveAttribute(
      "aria-pressed",
      "false",
    );

    fireEvent.click(screen.getByRole("button", { name: /Name D1/ }));

    expect(onSelect).toHaveBeenCalledWith("D1");
  });

  /**
   * Given the pitch with one token selected
   * When Tab reaches it
   * Then the group is one stop: only the selected token is in the tab order, and the arrows move
   *      between the others.
   */
  it("is one tab stop, and the arrows move focus between the tokens", () => {
    pitch({ selectedId: "D3" });

    const stops = screen
      .getAllByRole("button")
      .filter((button) => button.getAttribute("tabindex") === "0");
    expect(stops).toHaveLength(1);
    expect(stops[0]).toHaveAccessibleName(/Name D3/);

    stops[0].focus();
    fireEvent.keyDown(stops[0], { key: "ArrowRight" });

    expect(screen.getByRole("button", { name: /Name D4/ })).toHaveFocus();
  });

  /**
   * Given no selection
   * When the pitch is drawn
   * Then the first token is the one tab stop.
   */
  it("makes the first token the tab stop when nothing is selected", () => {
    pitch();

    const stops = screen
      .getAllByRole("button")
      .filter((button) => button.getAttribute("tabindex") === "0");
    expect(stops).toHaveLength(1);
    expect(stops[0]).toHaveAccessibleName(/Name GK/);
  });
});
