import { render, screen } from "@testing-library/react";
import { expect, it } from "vitest";

import { ChartContainer } from "./ChartContainer";

/**
 * Given a contrast theme, where a chart's own focus ring can vanish
 * When a chart is drawn
 * Then the drawing it holds gets a solid outline in the theme's highlight colour on focus
 */
it("outlines a focused chart in contrast themes", () => {
  render(
    <ChartContainer>
      <svg role="application" aria-label="Goals per season" />
    </ChartContainer>,
  );

  expect(screen.getByRole("application", { name: "Goals per season" }).parentElement).toHaveClass(
    "forced-colors:[&_svg:focus-visible]:outline-solid",
    "forced-colors:[&_svg:focus-visible]:outline-[Highlight]",
  );
});
