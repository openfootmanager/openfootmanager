import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { QuickStat } from "./PostMatchHelpers";

/** The widths of the bar's two segments, home first; none when the bar is empty. */
const segments = (container: HTMLElement) =>
  [...container.querySelectorAll<HTMLElement>("[style]")].map((segment) => segment.style.width);

describe("QuickStat", () => {
  /**
   * Given a match with no corners for either side
   * When the figure is drawn
   * Then its bar is empty: neither side is shown holding all of them.
   */
  it("leaves the bar empty when neither side has any", () => {
    const { container } = render(<QuickStat label="Corners" home={0} away={0} />);

    expect(segments(container)).toEqual([]);
  });

  /**
   * Given three corners to one
   * When the figure is drawn
   * Then the bar is split three quarters to one.
   */
  it("splits the bar by each side's figure", () => {
    const { container } = render(<QuickStat label="Corners" home={3} away={1} />);

    expect(segments(container)).toEqual(["75%", "25%"]);
  });

  /**
   * Given possession, which arrives as the home side's share
   * When it is drawn
   * Then the bar follows that share.
   */
  it("follows a share it is given", () => {
    const { container } = render(
      <QuickStat label="Possession" home="0%" away="100%" homePct={0} />,
    );

    expect(segments(container)).toEqual(["0%", "100%"]);
  });
});
