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
});
