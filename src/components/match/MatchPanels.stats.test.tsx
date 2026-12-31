import { render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { emptyTeamStats } from "../../test-utils/teamStats";
import { MatchStats } from "./MatchPanels";
import type { MatchSnapshot } from "./types";

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

/** A snapshot with no events at all, so any figure on screen can only come from the engine's. */
function snapshotWithFigures(): MatchSnapshot {
  return {
    events: [],
    home_possession_pct: 58,
    away_possession_pct: 42,
    home_yellows: {},
    away_yellows: {},
    home_stats: {
      ...emptyTeamStats(),
      shots: 7,
      shots_on_target: 4,
      fouls: 9,
      corners: 5,
      yellow_cards: 2,
    },
    away_stats: {
      ...emptyTeamStats(),
      shots: 3,
      shots_on_target: 1,
      fouls: 6,
      corners: 2,
      yellow_cards: 1,
    },
  } as unknown as MatchSnapshot;
}

/** The two figures drawn around a stat's label, home first. */
function figuresOf(label: string): [string | null, string | null] {
  const caption = screen.getByText(label);
  const row = caption.parentElement as HTMLElement;
  const figures = within(row).getAllByText(/./);
  return [figures[0].textContent, figures[figures.length - 1].textContent];
}

describe("MatchStats", () => {
  /**
   * Given a snapshot whose engine figures say 7 shots to 3 (4 to 1 on target), 9 fouls to 6,
   * 5 corners to 2 and 2 yellow cards to 1, and which carries no events,
   * When the stats tab is drawn,
   * Then each figure is the engine's: the screen counts nothing itself.
   */
  it("shows the engine's figures for each side", () => {
    render(<MatchStats snapshot={snapshotWithFigures()} />);

    expect(figuresOf("match.possession")).toEqual(["58%", "42%"]);
    expect(figuresOf("match.shots")).toEqual(["7", "3"]);
    expect(figuresOf("match.shotsOnTarget")).toEqual(["4", "1"]);
    expect(figuresOf("match.fouls")).toEqual(["9", "6"]);
    expect(figuresOf("match.corners")).toEqual(["5", "2"]);
    expect(figuresOf("match.yellowCards")).toEqual(["2", "1"]);
  });

  /** A stat's whole row: its figures, its label and its bar. */
  const rowOf = (label: string) =>
    screen.getByText(label).parentElement?.parentElement as HTMLElement;

  /** Given reduced motion, when possession changes, then each side takes its new width at once. */
  it.each([
    { side: "home", index: 0, width: "62%" },
    { side: "away", index: 1, width: "38%" },
  ])("skips the $side bar transition on a reduced motion update", ({ index, width }) => {
    const snapshot = snapshotWithFigures();
    const { rerender } = render(<MatchStats snapshot={snapshot} />);
    const updated = { ...snapshot, home_possession_pct: 62, away_possession_pct: 38 };
    rerender(<MatchStats snapshot={updated} />);

    const fill = rowOf("match.possession").querySelectorAll("[style]")[index];
    expect(fill).toHaveStyle({ width });
    // jsdom has no transitions, so check the same Tailwind override as ProgressBar.
    expect(fill).toHaveClass("motion-reduce:transition-none");
  });

  /**
   * Given a stat neither side has any of (no corners yet)
   * When the stats are drawn
   * Then its bar has no coloured part: a full bar in either team's colour would say one side had
   *      all of nothing.
   */
  it("draws no coloured bar for a stat neither side has any of", () => {
    const quiet = {
      ...snapshotWithFigures(),
      home_stats: emptyTeamStats(),
      away_stats: emptyTeamStats(),
    };
    const { container } = render(<MatchStats snapshot={quiet as unknown as MatchSnapshot} />);

    const corners = within(container).getByText("match.corners").parentElement
      ?.parentElement as HTMLElement;
    expect(corners.querySelectorAll("[style]")).toHaveLength(0);
  });

  /**
   * Given a stat one side leads (7 shots to 3)
   * When the stats are drawn
   * Then its bar has the two coloured parts.
   */
  it("draws both parts of the bar for a stat that has figures", () => {
    render(<MatchStats snapshot={snapshotWithFigures()} />);

    expect(rowOf("match.shots").querySelectorAll("[style]")).toHaveLength(2);
  });
});
