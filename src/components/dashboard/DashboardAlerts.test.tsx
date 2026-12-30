import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import DashboardAlerts from "./DashboardAlerts";
import type { DashboardAlert } from "./dashboardHelpers";

const alerts: DashboardAlert[] = Array.from({ length: 6 }, (_, index) => ({
  id: `alert-${index}`,
  severity: "info",
  tab: "Inbox",
  text: `Alert ${index}`,
}));

describe("DashboardAlerts", () => {
  /**
   * Given six alerts on a page that scrolls as a whole
   * When they are drawn
   * Then the list is not capped: the page's own scroll carries it.
   */
  it("leaves the list uncapped on a page that scrolls", () => {
    render(<DashboardAlerts alerts={alerts} onNavigate={vi.fn()} />);

    const list = screen.getByText("Alert 0").closest("button")?.parentElement;
    expect(list).not.toHaveClass("overflow-y-auto");
    expect(list).not.toHaveClass("max-h-24");
  });

  /**
   * Given six alerts above a tab that fills the workspace (Tactics)
   * When they are drawn
   * Then the list is capped and scrolls itself, so it cannot squeeze the tab below it to a strip
   *      at a small window or a large UI scale.
   */
  it("caps the list and scrolls it above a tab that fills the workspace", () => {
    render(<DashboardAlerts alerts={alerts} onNavigate={vi.fn()} scrolls />);

    const list = screen.getByText("Alert 0").closest("button")?.parentElement;
    expect(list).toHaveClass("max-h-24", "shrink-0", "overflow-y-auto");
  });

  /**
   * Given an alert about one section of a tab that is already open
   * When the player opens the alert
   * Then that section scrolls into view and takes focus, so the click leads somewhere
   */
  it("brings the section an alert is about into view and focus", async () => {
    const onNavigate = vi.fn();
    const scrollIntoView = vi.fn();
    render(
      <>
        <DashboardAlerts
          alerts={[
            { id: "board", severity: "warn", tab: "Home", text: "Warned", sectionId: "board-card" },
          ]}
          onNavigate={onNavigate}
        />
        <section
          id="board-card"
          tabIndex={-1}
          aria-label="Board"
          ref={(section) => {
            if (section) section.scrollIntoView = scrollIntoView;
          }}
        />
      </>,
    );

    fireEvent.click(screen.getByRole("button", { name: "Warned" }));

    expect(onNavigate).toHaveBeenCalledWith("Home");
    await waitFor(() => expect(screen.getByRole("region", { name: "Board" })).toHaveFocus());
    expect(scrollIntoView).toHaveBeenCalledWith({ block: "start" });
  });

  /**
   * Given an alert with nothing to open
   * When it is drawn
   * Then its words are there and it is not a button
   */
  it("draws an alert that opens nothing as a notice, not a button", () => {
    render(
      <DashboardAlerts
        alerts={[{ id: "board", severity: "warn", tab: null, text: "Warned" }]}
        onNavigate={vi.fn()}
      />,
    );

    expect(screen.getByText("Warned")).toBeInTheDocument();
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
  });

  it("draws nothing without alerts", () => {
    const { container } = render(<DashboardAlerts alerts={[]} onNavigate={vi.fn()} scrolls />);

    expect(container).toBeEmptyDOMElement();
  });
});
