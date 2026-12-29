import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import TacticsLineupFrame from "./TacticsLineupFrame";

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({ t: (key: string) => key }),
}));

let width = 0;
const observers = new Set<() => void>();

/** Makes every element measure `widthPx` wide, with a ResizeObserver that reports at once. */
function measureAs(widthPx: number): void {
  width = widthPx;
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(
    () => ({ width }) as DOMRect,
  );
  vi.stubGlobal(
    "ResizeObserver",
    class {
      private readonly notify: () => void;
      constructor(callback: () => void) {
        this.notify = callback;
      }
      observe(): void {
        observers.add(this.notify);
      }
      disconnect(): void {
        observers.delete(this.notify);
      }
    },
  );
}

/** The window is resized: every observer reports. */
function resizeTo(widthPx: number): void {
  width = widthPx;
  act(() => {
    for (const notify of observers) notify();
  });
}

function renderFrame() {
  return render(<TacticsLineupFrame table={<p>the table</p>} pitch={<p>the pitch</p>} />);
}

describe("TacticsLineupFrame", () => {
  afterEach(() => {
    observers.clear();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  /**
   * Given a lineup region wide enough for the table and the pitch (60rem or wider)
   * When it opens
   * Then the table and the pitch sit side by side and there is no view toggle.
   */
  it("puts the pitch beside the table where there is room", () => {
    measureAs(1000);
    renderFrame();

    expect(screen.getByText("the table")).toBeInTheDocument();
    expect(screen.getByText("the pitch")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "tactics.pitch" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "tactics.tableView" })).not.toBeInTheDocument();
  });

  /**
   * Given a lineup region too narrow for both (a 960 window beside the sidebar)
   * When it opens
   * Then the pitch is the view that opens, the table is not drawn, and the Pitch toggle is the
   *      pressed one.
   */
  it("opens on the pitch where there is no room for both", () => {
    measureAs(600);
    renderFrame();

    expect(screen.getByText("the pitch")).toBeInTheDocument();
    expect(screen.queryByText("the table")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "tactics.pitch" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(screen.getByRole("button", { name: "tactics.tableView" })).toHaveAttribute(
      "aria-pressed",
      "false",
    );
  });

  /**
   * Given the narrow lineup region showing the pitch
   * When Table view is pressed and then Pitch
   * Then the table takes the line and the pitch comes back; each toggle says which view is on.
   */
  it("switches between the pitch and the table in the narrow view", () => {
    measureAs(600);
    renderFrame();

    fireEvent.click(screen.getByRole("button", { name: "tactics.tableView" }));

    expect(screen.getByText("the table")).toBeInTheDocument();
    expect(screen.queryByText("the pitch")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "tactics.tableView" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(screen.getByRole("button", { name: "tactics.pitch" })).toHaveAttribute(
      "aria-pressed",
      "false",
    );

    fireEvent.click(screen.getByRole("button", { name: "tactics.pitch" }));

    expect(screen.getByText("the pitch")).toBeInTheDocument();
    expect(screen.queryByText("the table")).not.toBeInTheDocument();
  });

  /**
   * Given the narrow view showing the table
   * When the window widens until both fit, and narrows again
   * Then the wide layout shows both without a toggle, and the narrow layout returns to the view
   *      the manager had chosen (the table), not a default.
   */
  it("keeps the manager's view choice across a widening and narrowing", () => {
    measureAs(600);
    renderFrame();
    fireEvent.click(screen.getByRole("button", { name: "tactics.tableView" }));

    resizeTo(1000);
    expect(screen.getByText("the table")).toBeInTheDocument();
    expect(screen.getByText("the pitch")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "tactics.tableView" })).not.toBeInTheDocument();

    resizeTo(600);
    expect(screen.getByText("the table")).toBeInTheDocument();
    expect(screen.queryByText("the pitch")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "tactics.tableView" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
  });
});
