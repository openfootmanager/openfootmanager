import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { Lineups } from "./MatchPanels";
import type { MatchSnapshot } from "./types";
import { emptyTeamStats } from "../../test-utils/teamStats";

// Whether the backend's position table has arrived; a test says it has not.
const positionTableState = vi.hoisted(() => ({ arrived: true }));

vi.mock("../../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../../test-utils/positionTable");
  const { createPositionTable } = await import("../../lib/positionTable");
  const canned = cannedPositionsModule();
  const notArrived = createPositionTable([]);
  return {
    ...canned,
    usePositionTable: () => {
      const arrived = canned.usePositionTable();
      return positionTableState.arrived ? arrived : notArrived;
    },
  };
});
vi.mock("../../hooks/useConditionBands", async () => {
  const { cannedConditionBandsModule } = await import("../../test-utils/conditionBands");
  return cannedConditionBandsModule();
});
vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

const player = (id: string, name: string, position: string) => ({
  id,
  name,
  position,
  condition: 90,
});

// A forward listed before the keeper: the XI's own order is not the lines' order.
const snapshot = {
  home_team: {
    id: "h",
    name: "Home FC",
    formation: "4-4-2",
    players: [player("f", "Fwd Starter", "Forward"), player("g", "Keeper Starter", "Goalkeeper")],
  },
  away_team: { id: "a", name: "Away FC", formation: "4-4-2", players: [] },
  home_bench: [],
  away_bench: [],
  substitutions: [],
  home_stats: emptyTeamStats(),
  away_stats: emptyTeamStats(),
  home_yellows: {},
  away_yellows: {},
  sent_off: [],
  injured_off: [],
} as unknown as MatchSnapshot;

describe("Lineups", () => {
  /**
   * Given the position table has not arrived, so no line is known
   * When the lineups are drawn
   * Then the starters still show, in the XI's own order and with no group headings.
   */
  it("shows the starters, ungrouped, before the position table has loaded", () => {
    positionTableState.arrived = false;
    try {
      render(<Lineups snapshot={snapshot} />);

      const names = screen.getAllByText(/Starter/).map((element) => element.textContent);
      expect(names).toEqual(["Fwd Starter", "Keeper Starter"]);
      expect(screen.queryByText("common.positionGroups.Goalkeeper")).toBeNull();
    } finally {
      positionTableState.arrived = true;
    }
  });

  /**
   * Given the table has arrived
   * When the lineups are drawn
   * Then the starters are grouped by the table's lines, keeper first, each group headed by its
   *      translated name (never an English plural built from the position code).
   */
  it("groups the starters by the table's lines once it has loaded", () => {
    render(<Lineups snapshot={snapshot} />);

    const names = screen.getAllByText(/Starter/).map((element) => element.textContent);
    expect(names).toEqual(["Keeper Starter", "Fwd Starter"]);
    expect(screen.getByText("common.positionGroups.Goalkeeper")).toBeInTheDocument();
    expect(screen.queryByText("Goalkeepers")).toBeNull();
  });
});

describe("Lineups condition bars", () => {
  /**
   * Given a starter who has been sent off
   * When the lineup marks the dismissal
   * Then the name is struck through while the condition bar keeps its full contrast.
   */
  it("keeps a dismissed player's condition bar at full opacity", () => {
    render(<Lineups snapshot={{ ...snapshot, sent_off: ["f"] }} />);

    expect(screen.getByText("Fwd Starter")).toHaveClass("line-through");
    const fill = screen.getByTestId("lineup-condition-f");
    expect(fill.closest('[class*="opacity-"]')).toBeNull();
  });

  /**
   * Given a starter who has gone off injured and nobody sent off
   * When the lineup is drawn
   * Then his name is struck through and the injury is named, and nobody else's is.
   */
  it("marks a player who went off injured", () => {
    render(<Lineups snapshot={{ ...snapshot, injured_off: ["f"] }} />);

    expect(screen.getByText("Fwd Starter")).toHaveClass("line-through");
    expect(screen.getByText("Keeper Starter")).not.toHaveClass("line-through");
    expect(screen.getAllByText("match.eventTypes.Injury")).toHaveLength(1);
  });

  /**
   * Given one starter in each of the four condition bands
   * When the lineups are drawn
   * Then every backend fill sits on the same outlined chrome track.
   */
  it("fills each bar in the tone of the backend's band", () => {
    const lineup = {
      ...snapshot,
      home_team: {
        ...snapshot.home_team,
        players: [
          { ...player("a", "Ana", "Forward"), condition: 72 },
          { ...player("b", "Bo", "Forward"), condition: 30 },
          { ...player("c", "Cyd", "Forward"), condition: 20 },
          { ...player("d", "Dan", "Forward"), condition: 90 },
        ],
      },
    } as unknown as MatchSnapshot;

    render(<Lineups snapshot={lineup} />);

    for (const [id, tone] of Object.entries({ a: "fair", b: "low", c: "bad", d: "good" })) {
      const fill = screen.getByTestId(`lineup-condition-${id}`);
      expect(fill).toHaveClass(`bg-tone-${tone}-solid`);
      expect(fill.parentElement).toHaveClass("bg-chrome", "ring-1", "ring-line-strong");
    }
  });
});
