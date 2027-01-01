import { fireEvent, render, screen, within } from "@testing-library/react";
import type { ComponentProps } from "react";
import { beforeAll, describe, expect, it, vi } from "vitest";

import { i18nReady } from "../../../i18n";
import type { ConditionStatus } from "../../../store/types";
import type { EnginePlayerData } from "../types";
import { BenchTable, XiTable } from "./PlayerTables";

vi.mock("../../../hooks/useMoraleBands", () => ({
  useMoraleBands: () => ({ 62: { label_key: "tactics.moraleLevels.poor", tone: "low" } }),
}));

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) =>
      options && !("defaultValue" in options) ? `${key} ${JSON.stringify(options)}` : key,
  }),
}));
vi.mock("../../../hooks/useRatingTiers", () => ({
  useRatingTiers: () => () => "Rest",
}));
vi.mock("../../../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../../../test-utils/positionTable");
  return cannedPositionsModule();
});

beforeAll(async () => {
  await i18nReady;
});

const status = (band: string, tone: ConditionStatus["tone"]): ConditionStatus => ({
  band: band as ConditionStatus["band"],
  label_key: `be.condition.${band.toLowerCase()}`,
  tone,
});

const player = (id: string, name: string, position: string, ovr: number, condition: number) =>
  ({ id, name, position, ovr, condition }) as EnginePlayerData;

const ELEVEN: EnginePlayerData[] = [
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

/** What the match says each of the eleven plays, in a 4-4-2 nobody moved a slot of. */
const SLOT_POSITIONS: Record<string, string> = {
  gk: "Goalkeeper",
  d1: "LeftBack",
  d2: "CenterBack",
  d3: "CenterBack",
  d4: "RightBack",
  m1: "LeftMidfielder",
  m2: "CentralMidfielder",
  m3: "CentralMidfielder",
  m4: "RightMidfielder",
  f1: "Striker",
  f2: "Striker",
};

const conditionFor = (id: string) =>
  id === "m1" ? status("Exhausted", "low") : status("Fresh", "good");

function xiTable(overrides: Partial<ComponentProps<typeof XiTable>> = {}) {
  return render(
    <XiTable
      players={ELEVEN}
      slotPositions={SLOT_POSITIONS}
      sentOff={[]}
      injuredOff={[]}
      conditionOf={conditionFor}
      moraleOf={(id) => (id === "d1" ? 62 : undefined)}
      yellows={{}}
      knocks={{}}
      numberOf={(id) => ELEVEN.findIndex((p) => p.id === id) + 1}
      comingOn={{}}
      selectedId={null}
      onSelect={() => undefined}
      {...overrides}
    />,
  );
}

const BENCH: EnginePlayerData[] = [
  player("b1", "Barbosa", "Goalkeeper", 59, 100),
  player("b2", "Maes", "Defender", 56, 100),
  player("b3", "Stevens", "Midfielder", 74, 100),
];

function benchTable(overrides: Partial<ComponentProps<typeof BenchTable>> = {}) {
  return render(
    <BenchTable
      players={BENCH}
      conditionOf={() => status("Fresh", "good")}
      moraleOf={() => 48}
      numberOf={(id) => 13 + BENCH.findIndex((p) => p.id === id)}
      stagedOnIds={new Set()}
      substitutedOffIds={new Set()}
      canChoose
      onChoose={() => undefined}
      {...overrides}
    />,
  );
}

describe("XiTable", () => {
  /**
   * Given a 4-4-2 whose manager has a centre midfielder play as a defensive midfielder
   * When the table is drawn
   * Then his row names the position he plays, and the other centre midfielder keeps his.
   */
  it("names the position of a slot the manager moved", () => {
    xiTable({ slotPositions: { ...SLOT_POSITIONS, m2: "DefensiveMidfielder" } });

    expect(screen.getByRole("button", { name: /Schulz/ })).toHaveAccessibleName(
      /posAbbr\.DefensiveMidfielder/,
    );
    expect(screen.getByRole("button", { name: /#8, Midfielder/ })).toHaveAccessibleName(
      /posAbbr\.CentralMidfielder/,
    );
  });

  /**
   * Given the keeper was sent off and a reserve goalkeeper took the striker's place
   * When the table is drawn
   * Then he is a goalkeeper in the striker's slot, as the match says.
   */
  it("labels a goalkeeper who came on for a striker as a goalkeeper", () => {
    const reserve = player("rk", "Reserve", "Goalkeeper", 59, 100);
    xiTable({
      players: [...ELEVEN.slice(0, 10), reserve],
      slotPositions: { ...SLOT_POSITIONS, rk: "Goalkeeper" },
    });

    const row = screen.getByRole("button", { name: /Reserve/ });
    expect(row.getAttribute("aria-label")).toContain("common.posAbbr.Goalkeeper");
    expect(row.getAttribute("aria-label")).not.toContain("common.posAbbr.Striker");
  });

  /**
   * Given the eleven of a 4-4-2
   * When the table is drawn
   * Then each is one button in a labelled group, in the engine's slot order.
   */
  it("lists the eleven as buttons in a labelled group", () => {
    xiTable();

    const group = screen.getByRole("group", { name: "substitutions.onThePitch" });
    const rows = within(group).getAllByRole("button");
    expect(rows).toHaveLength(11);
    expect(rows[0]).toHaveAccessibleName(/Keeper/);
    expect(rows[10]).toHaveAccessibleName(/Nkosi/);
  });

  /**
   * Given the backend's band for a player's condition
   * When the table is drawn
   * Then the row names the band's word and shows his number: the screen compares nothing.
   */
  it("names each player's condition by the backend's band and number", () => {
    xiTable();

    expect(screen.getByRole("button", { name: /Winger.*Exhausted.*33/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Keeper.*Fresh.*88/ })).toBeInTheDocument();
  });

  /**
   * Given a booked player and a player who took a knock at 49'
   * When the table is drawn
   * Then each row carries the fact in words, and a plain row carries neither.
   */
  it("says a card and a knock in the row's name", () => {
    xiTable({ yellows: { d3: 1 }, knocks: { m1: 49 } });

    expect(
      screen.getByRole("button", { name: /Booked.*match\.eventTypes\.YellowCard/ }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: /Winger.*substitutions\.knockAt.*49/ }),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Keeper/ }).getAttribute("aria-label")).not.toMatch(
      /YellowCard|knockAt/,
    );
  });

  /**
   * Given a starter lined up to come off
   * When the table is drawn
   * Then his row says who replaces him.
   */
  it("shows who replaces a starter lined up to come off", () => {
    xiTable({ comingOn: { d2: { name: "Stevens", number: 16 } } });

    expect(
      screen.getByRole("button", { name: /Stopper.*substitutions\.replacedBy.*Stevens/ }),
    ).toBeInTheDocument();
    expect(screen.getByText("→ #16")).toBeInTheDocument();
  });

  /**
   * Given a selected starter
   * When another row is pressed
   * Then the selected row is pressed, and the screen is told which row was chosen.
   */
  it("shows the selection and reports a press", () => {
    const onSelect = vi.fn();
    xiTable({ selectedId: "d3", onSelect });

    expect(screen.getByRole("button", { name: /Booked/ })).toHaveAttribute("aria-pressed", "true");
    fireEvent.click(screen.getByRole("button", { name: /Stopper/ }));

    expect(onSelect).toHaveBeenCalledWith("d2");
  });

  /**
   * Given the table with one row selected
   * When Tab reaches it and the down arrow is pressed
   * Then the table is one stop and the arrows move between its rows.
   */
  it("is one tab stop and the up and down arrows move between rows", () => {
    xiTable({ selectedId: "d3" });

    const stops = screen
      .getAllByRole("button")
      .filter((button) => button.getAttribute("tabindex") === "0");
    expect(stops).toHaveLength(1);
    stops[0].focus();
    fireEvent.keyDown(stops[0], { key: "ArrowDown" });

    expect(screen.getByRole("button", { name: /Rightback/ })).toHaveFocus();
  });

  /**
   * Given a player who was sent off
   * When the table is drawn
   * Then his row says so and cannot be chosen: nobody can replace him.
   */
  it("shows a sent-off player but does not let him be chosen", () => {
    xiTable({ sentOff: ["f2"] });

    const row = screen.getByRole("button", { name: /Nkosi/ });
    expect(row).toBeDisabled();
    expect(row).toHaveAccessibleName(/match\.eventTypes\.RedCard/);
  });

  const tabStops = () =>
    screen.getAllByRole("button").filter((button) => button.getAttribute("tabindex") === "0");

  /**
   * Given the keeper (the first row) was sent off and nothing is selected
   * When the table is drawn
   * Then its one tab stop is the first row that can be pressed, not the keeper's disabled one.
   */
  it("makes the first enabled row the tab stop when the first row is sent off", () => {
    xiTable({ sentOff: ["gk"] });

    expect(tabStops()).toHaveLength(1);
    expect(tabStops()[0]).toBeEnabled();
    expect(tabStops()[0]).toHaveAccessibleName(/Fullback/);
  });

  /**
   * Given a sent-off player (the third row) between two others
   * When the down arrow is pressed on the row above him
   * Then focus goes past him to the next row that can be pressed.
   */
  it("moves the arrows past a sent-off row", () => {
    xiTable({ sentOff: ["d2"], selectedId: "d1" });

    const stop = tabStops()[0];
    stop.focus();
    fireEvent.keyDown(stop, { key: "ArrowDown" });

    expect(screen.getByRole("button", { name: /Booked/ })).toHaveFocus();
  });

  /**
   * Given the keeper was sent off
   * When Home is pressed on a row
   * Then focus goes to the first row that can be pressed.
   */
  it("sends Home to the first enabled row", () => {
    xiTable({ sentOff: ["gk"], selectedId: "d3" });

    const stop = tabStops()[0];
    stop.focus();
    fireEvent.keyDown(stop, { key: "Home" });

    expect(screen.getByRole("button", { name: /Fullback/ })).toHaveFocus();
  });

  /** Given a narrow table, when the morale column folds, then the header and number share a breakpoint and the row still names the level. */
  it("returns morale space to the player name below 24rem", () => {
    xiTable();
    const row = screen.getByRole("button", { name: /Fullback/ });
    const header = screen.getByText("substitutions.moraleColumn");
    const cell = within(row).getByTitle(/62 · Poor/);
    for (const element of [header, cell.parentElement]) {
      expect(element).toHaveClass("hidden", "@[24rem]:block");
    }
    expect(row).toHaveClass("grid-cols-[1.5rem_2.25rem_minmax(0,1fr)_5.5rem_2.25rem]");
    expect(row).toHaveAccessibleName(/Poor/);
  });

  /**
   * Given the backend has a morale for one player and none for the others
   * When the table is drawn
   * Then his row names it and shows the number, and the others show a dash.
   */
  it("shows each player's morale as the backend gives it", () => {
    xiTable();

    expect(screen.getByRole("button", { name: /Fullback/ })).toHaveAccessibleName(
      /substitutions\.moraleValue.*62.*Poor/,
    );
    expect(screen.getByRole("button", { name: /Keeper/ })).not.toHaveAccessibleName(/moraleValue/);
    const cell = screen.getByTitle("common.morale · 62 · Poor");
    expect(cell).toHaveTextContent("62");
    expect(cell).toHaveClass("text-tone-low");
  });

  /**
   * Given a starter lined up to come off for a bench player with no shirt number
   * When the table is drawn
   * Then the chip names the player: it does not print a number sign before a name.
   */
  it("names the replacement on the chip when he has no shirt number", () => {
    xiTable({ comingOn: { d2: { name: "Stevens", number: null } } });

    expect(screen.getByText("→ Stevens")).toBeInTheDocument();
    expect(screen.queryByText("→ #Stevens")).not.toBeInTheDocument();
  });
});

describe("BenchTable", () => {
  /**
   * Given the pointer resting on one bench row
   * When the keyboard moves the focus to another row
   * Then the preview is the focused row's, the one Enter would stage, and it falls back to the
   *      pointer's row when the focus leaves.
   */
  it("shows the row the keyboard moved to, not the one the pointer rests on", () => {
    const onPreview = vi.fn();
    benchTable({ onPreview });
    const pointed = screen.getByRole("button", { name: /Maes/ });
    const focused = screen.getByRole("button", { name: /Stevens/ });

    fireEvent.mouseEnter(pointed);
    fireEvent.focus(focused);
    expect(onPreview).toHaveBeenLastCalledWith("b3");

    fireEvent.blur(focused);
    expect(onPreview).toHaveBeenLastCalledWith("b2");
  });

  /**
   * Given a bench row that holds the focus and then has the pointer pass over it and leave
   * When the pointer leaves
   * Then the preview is still the focused row's, and it clears only when the focus goes too.
   */
  it("keeps the focused row's preview when the pointer leaves it", () => {
    const onPreview = vi.fn();
    benchTable({ onPreview });
    const row = screen.getByRole("button", { name: /Stevens/ });

    fireEvent.focus(row);
    fireEvent.mouseEnter(row);
    fireEvent.mouseLeave(row);
    expect(onPreview).toHaveBeenLastCalledWith("b3");

    fireEvent.blur(row);
    expect(onPreview).toHaveBeenLastCalledWith(null);
  });

  /**
   * Given a goalkeeper already substituted off who sorts first on the bench, and a starter chosen
   * When the table is drawn
   * Then its one tab stop is the first row that can be pressed, not his disabled one.
   */
  it("makes the first enabled row the tab stop when the first row is a player already off", () => {
    benchTable({ substitutedOffIds: new Set(["b1"]) });

    const stops = screen
      .getAllByRole("button")
      .filter((button) => button.getAttribute("tabindex") === "0");
    expect(stops).toHaveLength(1);
    expect(stops[0]).toBeEnabled();
    expect(stops[0]).toHaveAccessibleName(/Maes/);
  });

  /**
   * Given a bench handed over as a midfielder, a forward, a goalkeeper and a defender (#371)
   * When the table is drawn
   * Then the rows run goalkeeper, defence, midfield, attack, as the eleven do.
   */
  it("lists the bench in goalkeeper, defence, midfield, attack order", () => {
    benchTable({
      players: [
        player("b3", "Stevens", "Midfielder", 74, 100),
        player("b4", "Ndiaye", "Forward", 61, 100),
        player("b1", "Barbosa", "Goalkeeper", 59, 100),
        player("b2", "Maes", "Defender", 56, 100),
      ],
    });

    const names = within(screen.getByRole("group", { name: "match.bench" }))
      .getAllByRole("button")
      .map((row) => /Barbosa|Maes|Stevens|Ndiaye/.exec(row.getAttribute("aria-label") ?? "")?.[0]);
    expect(names).toEqual(["Barbosa", "Maes", "Stevens", "Ndiaye"]);
  });

  /**
   * Given three on the bench and a starter chosen to come off
   * When the table is drawn and a row is pressed
   * Then the screen is told which bench player was chosen.
   */
  it("reports the bench player chosen", () => {
    const onChoose = vi.fn();
    benchTable({ onChoose });

    fireEvent.click(screen.getByRole("button", { name: /Stevens/ }));

    expect(onChoose).toHaveBeenCalledWith("b3");
  });

  /**
   * Given no starter chosen yet
   * When the table is drawn
   * Then no bench row can be pressed, and the table says why in words.
   */
  it("cannot be pressed until a starter is chosen, and says why", () => {
    benchTable({ canChoose: false });

    for (const row of screen.getAllByRole("button")) expect(row).toBeDisabled();
    expect(screen.getByText("substitutions.chooseWhoComesOff")).toBeInTheDocument();
  });

  /**
   * Given a bench player already lined up to come on, and one who was substituted off earlier
   * When the table is drawn
   * Then the first is marked staged, and the second says he is off for good and cannot be chosen.
   */
  it("marks a staged player and shuts out one who is already off", () => {
    benchTable({ stagedOnIds: new Set(["b2"]), substitutedOffIds: new Set(["b3"]) });

    expect(screen.getByRole("button", { name: /Maes.*substitutions\.staged/ })).toBeInTheDocument();
    const off = screen.getByRole("button", { name: /Stevens.*substitutions\.alreadyOff/ });
    expect(off).toBeDisabled();
  });

  /**
   * Given a bench player who was substituted off earlier, in a table too narrow for a chip
   * When the table is drawn
   * Then the mark is an icon with a tooltip, not a text chip that squeezes his name.
   */
  it("marks a player already off with an icon and a tooltip, not a text chip", () => {
    benchTable({ substitutedOffIds: new Set(["b3"]) });

    expect(screen.getByTitle("substitutions.alreadyOff")).toBeInTheDocument();
    expect(screen.queryByText("substitutions.alreadyOff")).not.toBeInTheDocument();
  });

  /**
   * Given the bench
   * When the table is drawn
   * Then each row names the backend's condition word and his overall rating.
   */
  it("names each bench player's condition and overall rating", () => {
    benchTable();

    expect(screen.getByRole("button", { name: /Barbosa.*Fresh.*100/ })).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: /Barbosa.*common\.overallRating/ }),
    ).toBeInTheDocument();
  });
});

/** Given a chosen defender, when focus moves down, then the edge stays with the defender. */
it("keeps the selected starter distinct from the focused row", () => {
  xiTable({ selectedId: "d3" });
  const chosen = screen.getByRole("button", { name: /Booked/, pressed: true });
  const next = screen.getByRole("button", { name: /Rightback/, pressed: false });
  chosen.focus();
  fireEvent.keyDown(chosen, { key: "ArrowDown" });
  expect(next).toHaveFocus();
  expect(chosen).toHaveClass("forced-colors:border-l-4");
  expect(next).not.toHaveClass("forced-colors:border-l-4");
  expect(chosen).not.toHaveClass("forced-colors:forced-color-adjust-none");
});

/** Given a staged substitute, when the chip folds away, then the row still carries the edge. */
it("marks staged substitutes even without the wide badge", () => {
  benchTable({ stagedOnIds: new Set(["b2"]) });
  expect(screen.getByRole("button", { name: /Maes/, pressed: true })).toHaveClass(
    "forced-colors:border-l-4",
  );
  expect(screen.getByRole("button", { name: /Stevens/, pressed: false })).not.toHaveClass(
    "forced-colors:border-l-4",
  );
});

/** Given a booked starter, when selected, then his card stays visible beside the row marker. */
it("keeps a visible card on the chosen starter", () => {
  xiTable({ selectedId: "d3", yellows: { d3: 1 } });
  const row = screen.getByRole("button", { name: /Booked.*YellowCard/, pressed: true });
  expect(row).toHaveClass("forced-colors:border-l-4");
  expect(row.children[2].lastElementChild).toHaveClass("forced-colors:bg-[CanvasText]");
});
