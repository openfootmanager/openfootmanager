import { fireEvent, render, screen, within } from "@testing-library/react";
import { beforeAll, describe, expect, it } from "vitest";

import { i18nReady } from "../../i18n";
import type { NamedCompetition } from "../../lib/competitionName";
import type { BoardPreview } from "../../store/generated/BoardPreview";
import { boardPreview, midSeasonBoardPreview } from "../../test-utils/boardPreview";
import BoardPreviewCards from "./BoardPreviewCards";

beforeAll(async () => {
  await i18nReady;
});

function renderCards(preview: BoardPreview, competitions?: NamedCompetition[]) {
  render(<BoardPreviewCards preview={preview} competitions={competitions} headingLevel={5} />);
}

/** The card under the heading `name`, one below the heading the cards sit under. */
function card(name: string): HTMLElement {
  const item = screen.getByRole("heading", { level: 5, name }).closest("li");
  if (!item) throw new Error(`no card is headed ${name}`);
  return item;
}

describe("BoardPreviewCards", () => {
  /**
   * Given a board that would ask for a whole season
   * When its preview is drawn
   * Then the league card names the place or the points as one target, the wage budget has a card
   *      of its own, and the wins are said to be hoped for and not judged
   */
  it("shows one target, the wages apart from it and the wins as a milestone", () => {
    renderCards(boardPreview());

    expect(card("League target")).toHaveTextContent("Target: 5th or better, or 52 points");
    expect(card("League target")).toHaveTextContent("Premier Division");
    expect(card("Wage budget")).toHaveTextContent("Keep wage spending at or below 100% of budget");
    expect(card("League wins")).toHaveTextContent("Hoped for, not judged: 15 league wins");
    expect(screen.getAllByRole("listitem")).toHaveLength(3);
  });

  /**
   * Given a board that would ask for points and no place
   * When its preview is drawn
   * Then the target is the points alone
   */
  it("shows the points alone when no place would do", () => {
    renderCards(boardPreview({ position_target: null }));

    expect(within(card("League target")).getByText("Target: 52 points")).toBeInTheDocument();
  });

  /**
   * Given a club whose league season is under way
   * When its preview is drawn
   * Then the target is points from the matches left, with no place, and not said of a takeover
   *      that has not happened
   */
  it("asks for points from the matches left in mid-season", () => {
    renderCards(midSeasonBoardPreview());

    expect(
      within(card("League target")).getByText("Target: 21 points from the 18 matches left"),
    ).toBeInTheDocument();
    expect(card("League target")).not.toHaveTextContent("or better");
    expect(card("League wins")).toHaveTextContent("6 league wins");
  });

  /**
   * Given a preview the user has no season at the club to be measured by yet
   * When it is drawn
   * Then no progress, verdict or count of wins so far is shown
   */
  it("claims nothing of the user's own season", () => {
    renderCards(midSeasonBoardPreview());

    for (const claim of [/course/i, /to play/, /so far/, /judged yet/, /Wage budget kept/]) {
      expect(screen.queryByText(claim)).toBeNull();
    }
  });

  /**
   * Given a board that forecast the club
   * When its preview is drawn and the reasons are opened
   * Then they start closed, and read as on Home's card
   */
  it("gives the board's reasons when it has them", () => {
    renderCards(boardPreview());
    const why = screen.getByRole("button", { name: "Why the board expects this" });
    expect(why).toHaveAttribute("aria-expanded", "false");

    fireEvent.click(why);

    expect(why).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByText("Squad rated 6 of 20 by Club OVR: worth 57.5 pts")).toBeInTheDocument();
  });

  /**
   * Given a board that made no forecast of the club
   * When its preview is drawn
   * Then there are no reasons to open
   */
  it("offers no reasons when the board made no forecast", () => {
    renderCards(boardPreview({ basis: null }));

    expect(screen.queryByRole("button")).toBeNull();
  });

  /**
   * Given a board that would set no wage budget and hope for no wins
   * When its preview is drawn
   * Then there is no empty card for either
   */
  it("draws no card for what the board would not ask", () => {
    renderCards(boardPreview({ expected_wins: 0 }, null));

    expect(screen.getAllByRole("heading")).toHaveLength(1);
  });

  /**
   * Given a league whose entry in the world carries its country
   * When the preview is drawn
   * Then the target names the league from that entry
   */
  it("names the league from the world's own entry", () => {
    renderCards(boardPreview(), [{ id: "l1", name: "England Premier Division" }]);

    expect(card("League target")).toHaveTextContent("England Premier Division");
  });
});
