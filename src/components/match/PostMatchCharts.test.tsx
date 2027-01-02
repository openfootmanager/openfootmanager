import { render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { expect, it, vi } from "vitest";

import { PossessionDonut } from "./PostMatchCharts";

// jsdom has no chart dimensions. Expose the fills that Recharts receives in slice order.
vi.mock("recharts", () => {
  const passthrough = ({ children }: { children: ReactNode }) => <div>{children}</div>;
  return {
    ResponsiveContainer: passthrough,
    PieChart: passthrough,
    Pie: passthrough,
    Cell: ({ fill }: { fill: string }) => (
      <span data-testid="slice" style={{ backgroundColor: fill }} />
    ),
    Tooltip: () => null,
  };
});

/** Given different club kits, when the legend renders, then each percentage identifies its slice. */
it.each([
  { side: "home", index: 0, percent: "60%", kit: "#dc2626" },
  { side: "away", index: 1, percent: "40%", kit: "#16a34a" },
])("pairs the $side possession percentage with its kit colour", ({ index, percent, kit }) => {
  render(
    <PossessionDonut
      homePct={60}
      awayPct={40}
      homeTeamName="Red FC"
      awayTeamName="Green FC"
      homeColor="#dc2626"
      awayColor="#16a34a"
      label="Possession"
    />,
  );

  const slice = screen.getAllByTestId("slice")[index];
  expect(slice).toHaveStyle({ backgroundColor: kit });
  // The home percentage is also shown in the centre of the chart.
  const swatches = screen
    .getAllByText(percent)
    .flatMap((label) => Array.from(label.querySelectorAll('[aria-hidden="true"]')));
  expect(swatches).toHaveLength(1);
  expect(swatches[0]).toHaveStyle({ backgroundColor: kit });
  expect(swatches[0]).toHaveClass("border", "border-fg-muted");
});
