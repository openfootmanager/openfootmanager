import { describe, it, expect } from "vitest";
import { render, screen } from "@testing-library/react";
import { ProgressBar } from "./ProgressBar";

describe("ProgressBar", () => {
  /** Given a named bar, when colours are forced, then the fill fits inside the original height. */
  it.each([
    { size: "sm", height: "h-1.5", tone: "good" },
    { size: "md", height: "h-2.5", tone: undefined },
    { size: "lg", height: "h-4", tone: "bad" },
  ] as const)("keeps a bordered $size track around the highlight", ({ size, height, tone }) => {
    render(<ProgressBar value={63} label="Condition" size={size} tone={tone} />);
    const track = screen.getByRole("progressbar", { name: "Condition" });
    expect(track).toHaveClass(
      height,
      "forced-colors:forced-color-adjust-none",
      "forced-colors:border",
      "forced-colors:border-[ButtonText]",
      "forced-colors:bg-[ButtonFace]",
    );
    expect(track.firstElementChild).toHaveClass(
      "forced-colors:bg-[Highlight]",
      "forced-colors:h-full",
    );
    expect(track.firstElementChild).toHaveStyle({ width: "63%" });
  });

  it("renders without crashing", () => {
    const { container } = render(<ProgressBar value={50} />);
    expect(container.firstChild).toBeInTheDocument();
  });

  it("clamps value to 0-100 range (upper)", () => {
    render(<ProgressBar value={150} showLabel />);
    expect(screen.getByText("100%")).toBeInTheDocument();
  });

  it("clamps value to 0-100 range (lower)", () => {
    render(<ProgressBar value={-20} showLabel />);
    expect(screen.getByText("0%")).toBeInTheDocument();
  });

  it("shows label when showLabel is true", () => {
    render(<ProgressBar value={75} showLabel />);
    expect(screen.getByText("75%")).toBeInTheDocument();
  });

  it("does not show label by default", () => {
    render(<ProgressBar value={75} />);
    expect(screen.queryByText("75%")).not.toBeInTheDocument();
  });

  it("uses auto variant: positive for >= 70", () => {
    const { container } = render(<ProgressBar value={80} />);
    const bar = container.querySelector("[style]") as HTMLElement;
    expect(bar.className).toContain("bg-positive-solid");
  });

  it("uses auto variant: warning for 40-69", () => {
    const { container } = render(<ProgressBar value={55} />);
    const bar = container.querySelector("[style]") as HTMLElement;
    expect(bar.className).toContain("bg-warning-solid");
  });

  it("uses auto variant: danger for < 40", () => {
    const { container } = render(<ProgressBar value={20} />);
    const bar = container.querySelector("[style]") as HTMLElement;
    expect(bar.className).toContain("bg-danger-solid");
  });

  it("uses explicit variant when specified", () => {
    const { container } = render(<ProgressBar value={80} variant="primary" />);
    const bar = container.querySelector("[style]") as HTMLElement;
    expect(bar.className).toContain("bg-primary-500");
  });

  /**
   * Given a player who asks the system for less motion
   * When a bar is drawn
   * Then its fill carries the class that turns the animation off for them.
   */
  it("does not animate its fill when the player asks for less motion", () => {
    render(<ProgressBar value={50} label="Condition" />);
    const track = screen.getByRole("progressbar", { name: "Condition" });
    expect(track.firstElementChild).toHaveClass("motion-reduce:transition-none");
  });

  it("applies sm height by default", () => {
    const { container } = render(<ProgressBar value={50} />);
    const bar = container.querySelector("[style]") as HTMLElement;
    expect(bar.className).toContain("h-1.5");
  });

  it("applies md height", () => {
    const { container } = render(<ProgressBar value={50} size="md" />);
    const bar = container.querySelector("[style]") as HTMLElement;
    expect(bar.className).toContain("h-2.5");
  });

  it("applies lg height", () => {
    const { container } = render(<ProgressBar value={50} size="lg" />);
    const bar = container.querySelector("[style]") as HTMLElement;
    expect(bar.className).toContain("h-4");
  });

  it("sets width style to match value", () => {
    const { container } = render(<ProgressBar value={65} />);
    const bar = container.querySelector("[style]") as HTMLElement;
    expect(bar.style.width).toBe("65%");
  });

  /**
   * Given a value of 95 that the backend rates bad
   * When the bar is drawn with the backend's tone
   * Then it fills in that tone, not in a colour of its own picked from the number.
   */
  it("fills with the backend's tone, not a colour from the value", () => {
    render(<ProgressBar value={95} tone="bad" label="Condition" />);
    const fill = screen.getByRole("progressbar", { name: "Condition" }).firstElementChild;
    expect(fill?.className).toContain("bg-tone-bad-solid");
    expect(fill?.className).not.toContain("bg-positive-solid");
  });

  /**
   * Given a condition bar with a backend tone
   * When the bar is drawn on a panel
   * Then the solid fill sits on an outlined chrome track.
   */
  it.each(["good", "fair", "low", "bad"] as const)(
    "sets the %s condition fill apart from its track",
    (tone) => {
      render(<ProgressBar value={30} tone={tone} label="Condition" />);
      const track = screen.getByRole("progressbar", { name: "Condition" });
      expect(track).toHaveClass("bg-chrome", "ring-1", "ring-line-strong");
      expect(track).not.toHaveClass("bg-line");
      expect(track.firstElementChild).toHaveClass(`bg-tone-${tone}-solid`);
    },
  );

  /**
   * Given a caller that names the bar
   * When it is drawn
   * Then a screen reader hears a progress bar with that name, its value (clamped to 0-100) and its
   *      range.
   */
  it("is a named progress bar with its value and range when the caller labels it", () => {
    render(<ProgressBar value={130} label="Average condition" />);
    const bar = screen.getByRole("progressbar", { name: "Average condition" });
    expect(bar).toHaveAttribute("aria-valuenow", "100");
    expect(bar).toHaveAttribute("aria-valuemin", "0");
    expect(bar).toHaveAttribute("aria-valuemax", "100");
  });

  /**
   * Given a caller that draws the bar beside a figure without naming it
   * When it is drawn
   * Then it is no unnamed progress bar: an unnamed one is announced with no idea what it measures.
   */
  it("is no progress bar without a label", () => {
    render(<ProgressBar value={50} />);
    expect(screen.queryByRole("progressbar")).toBeNull();
  });

  it("merges custom className", () => {
    const { container } = render(<ProgressBar value={50} className="my-bar" />);
    const el = container.firstChild as HTMLElement;
    expect(el.className).toContain("my-bar");
  });
});
