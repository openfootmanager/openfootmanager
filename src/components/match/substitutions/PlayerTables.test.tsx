import { fireEvent, render, screen, within } from "@testing-library/react";
import type { ComponentProps } from "react";
import { beforeAll, describe, expect, it, vi } from "vitest";

import { i18nReady } from "../../../i18n";
import type { ConditionStatus } from "../../../store/types";
import type { EnginePlayerData } from "../types";
import { BenchTable, XiTable } from "./PlayerTables";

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
  player("f2", "Striker", "Forward", 75, 38),
];

const conditionFor = (id: string) =>
  id === "m1" ? status("Exhausted", "low") : status("Fresh", "good");

function xiTable(overrides: Partial<ComponentProps<typeof XiTable>> = {}) {
  return render(
    <XiTable
      formation="4-4-2"
      players={ELEVEN}
      sentOff={[]}
      conditionOf={conditionFor}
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
    expect(rows[10]).toHaveAccessibleName(/Striker/);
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

    const row = screen.getByRole("button", { name: /Striker/ });
    expect(row).toBeDisabled();
    expect(row).toHaveAccessibleName(/match\.eventTypes\.RedCard/);
  });
});

describe("BenchTable", () => {
  /**
   * Given a bench handed over as a midfielder, a forward, a goalkeeper and a defender (#371)
   * When the table is drawn
   * Then the rows run goalkeeper, defence, midfield, attack, as the eleven do.
   */
  it("lists the bench in goalkeeper, defence, midfield, attack order", () => {
    benchTable({
      players: [
        player("b3", "Stevens", "Midfielder", 74, 100),
        player("b4", "Forward", "Forward", 61, 100),
        player("b1", "Barbosa", "Goalkeeper", 59, 100),
        player("b2", "Maes", "Defender", 56, 100),
      ],
    });

    const names = within(screen.getByRole("group", { name: "match.bench" }))
      .getAllByRole("button")
      .map((row) => /Barbosa|Maes|Stevens|Forward/.exec(row.getAttribute("aria-label") ?? "")?.[0]);
    expect(names).toEqual(["Barbosa", "Maes", "Stevens", "Forward"]);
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

    screen.getAllByRole("button").forEach((row) => expect(row).toBeDisabled());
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
