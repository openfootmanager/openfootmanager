import { fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

import { SegmentedControl } from "./SegmentedControl";

const PACES = [
  { value: "slow", label: "Slow" },
  { value: "normal", label: "Normal" },
  { value: "fast", label: "Fast" },
  { value: "max", label: "Max" },
] as const;
type Pace = (typeof PACES)[number]["value"];

function Harness({ emphasis }: { emphasis?: "quiet" | "strong" | "outlined" }) {
  const [pace, setPace] = useState<Pace>("normal");
  return (
    <>
      <span id="speed-label">Speed</span>
      <SegmentedControl
        labelledBy="speed-label"
        options={PACES}
        value={pace}
        onChange={setPace}
        emphasis={emphasis}
      />
    </>
  );
}

describe("SegmentedControl", () => {
  /** Given each emphasis, when focus moves, then only the new choice has the system highlight. */
  it.each(["quiet", "strong", "outlined"] as const)(
    "moves the contrast highlight and focus together for %s choices",
    (emphasis) => {
      render(<Harness emphasis={emphasis} />);
      const normal = screen.getByRole("radio", { name: "Normal" });
      normal.focus();
      fireEvent.keyDown(normal, { key: "ArrowRight" });
      const fast = screen.getByRole("radio", { name: "Fast" });
      expect(fast).toHaveFocus();
      expect(fast).toHaveClass(
        "forced-colors:forced-color-adjust-none",
        "forced-colors:bg-[Highlight]",
        "forced-colors:text-[HighlightText]",
        "forced-colors:focus-visible:outline-current",
        "forced-colors:focus-visible:-outline-offset-2",
      );
      expect(normal).toHaveClass(
        "forced-colors:bg-[ButtonFace]",
        "forced-colors:text-[ButtonText]",
      );
      expect(normal).not.toHaveClass("forced-colors:bg-[Highlight]");
    },
  );

  /** Given a paused speed, when play resumes, then the choice keeps its fill and loses its underline. */
  it("distinguishes a paused speed from a running one in contrast themes", () => {
    const { rerender } = render(<Harness emphasis="outlined" />);
    const speed = screen.getByRole("radio", { name: "Normal" });
    expect(speed).toHaveClass("forced-colors:bg-[Highlight]", "forced-colors:underline");
    rerender(<Harness emphasis="strong" />);
    expect(speed).toHaveClass("forced-colors:bg-[Highlight]");
    expect(speed).not.toHaveClass("forced-colors:underline");
  });

  /** Given a disabled group, when colours are forced, then the grey choices keep one underline. */
  it("distinguishes the chosen disabled option in GrayText", () => {
    render(
      <SegmentedControl
        labelledBy="speed"
        options={PACES}
        value="normal"
        disabled
        onChange={vi.fn()}
      />,
    );
    const normal = screen.getByRole("radio", { name: "Normal" });
    const fast = screen.getByRole("radio", { name: "Fast" });
    for (const option of [normal, fast]) {
      expect(option).toHaveClass(
        "forced-colors:disabled:text-[GrayText]",
        "forced-colors:disabled:bg-[ButtonFace]",
        "forced-colors:disabled:opacity-100",
      );
    }
    expect(normal).toHaveClass("forced-colors:disabled:underline");
    expect(fast).not.toHaveClass("forced-colors:disabled:underline");
  });

  /**
   * Given four options with Normal chosen,
   * when they render,
   * then they are a radio group named by its visible label, Normal is checked and is the one tab stop.
   */
  it("is a radio group named by its label, with the chosen option the one tab stop", () => {
    render(<Harness />);
    expect(screen.getByRole("radiogroup", { name: "Speed" })).toBeInTheDocument();
    const radios = screen.getAllByRole("radio");
    expect(radios.map((radio) => radio.getAttribute("aria-checked"))).toEqual([
      "false",
      "true",
      "false",
      "false",
    ]);
    expect(radios.map((radio) => radio.tabIndex)).toEqual([-1, 0, -1, -1]);
  });

  /** Given the options, when one is clicked, then onChange gets its value. */
  it("chooses an option on click", () => {
    const onChange = vi.fn();
    render(<SegmentedControl labelledBy="x" options={PACES} value="normal" onChange={onChange} />);
    fireEvent.click(screen.getByRole("radio", { name: "Fast" }));
    expect(onChange).toHaveBeenCalledWith("fast");
  });

  /**
   * Given Normal focused,
   * when the arrow keys (up and down too, as in any radio group), Home and End are pressed,
   * then the choice and the focus move together, wrapping at both ends.
   */
  it("moves the choice and the focus with the arrow keys", () => {
    render(<Harness />);
    const normal = screen.getByRole("radio", { name: "Normal" });
    normal.focus();

    fireEvent.keyDown(normal, { key: "ArrowDown" });
    expect(screen.getByRole("radio", { name: "Fast" })).toHaveAttribute("aria-checked", "true");
    expect(screen.getByRole("radio", { name: "Fast" })).toHaveFocus();

    fireEvent.keyDown(screen.getByRole("radio", { name: "Fast" }), { key: "End" });
    fireEvent.keyDown(screen.getByRole("radio", { name: "Max" }), { key: "ArrowRight" });
    expect(screen.getByRole("radio", { name: "Slow" })).toHaveFocus();
  });

  /**
   * Given the strong emphasis (a setting the player watches, like the match speed),
   * then the chosen option is filled with the selected fill; given the quiet one, it is raised.
   */
  it("fills the chosen option when strong and raises it when quiet", () => {
    const { unmount } = render(<Harness emphasis="strong" />);
    expect(screen.getByRole("radio", { name: "Normal" })).toHaveClass("bg-selected-fill");
    unmount();
    render(<Harness emphasis="quiet" />);
    expect(screen.getByRole("radio", { name: "Normal" })).toHaveClass("bg-panel");
  });

  /**
   * Given a control filling its width (the match speed in a narrow side panel)
   * When its labels are too long for one row (Russian, or German at a large text size)
   * Then the options wrap onto another row instead of scrolling one out of sight.
   */
  it("wraps a filled control's options instead of scrolling them", () => {
    render(
      <SegmentedControl labelledBy="x" options={PACES} value="normal" onChange={vi.fn()} fill />,
    );
    const track = screen.getByRole("radiogroup");
    expect(track).toHaveClass("flex-wrap");
    expect(track).not.toHaveClass("overflow-x-auto");
    expect(track).not.toHaveClass("inline-flex");
    expect(screen.getByRole("radio", { name: "Fast" })).toHaveClass("flex-auto");
  });

  /**
   * Given the outlined emphasis (a setting that is chosen but not running, like a paused match's
   * speed), then the chosen option is outlined in the positive colour, not filled or merely raised.
   */
  it("outlines the chosen option when outlined", () => {
    render(<Harness emphasis="outlined" />);
    const normal = screen.getByRole("radio", { name: "Normal" });
    expect(normal).toHaveClass("ring-2", "ring-inset", "ring-selected", "text-selected");
    expect(normal).not.toHaveClass("bg-selected-fill");
  });

  /** Given a group that must not wrap, when the arrows reach an end, then the choice stays there. */
  it("stops at the ends when it doesn't wrap", () => {
    const onChange = vi.fn();
    render(
      <SegmentedControl
        labelledBy="x"
        options={PACES}
        value="max"
        onChange={onChange}
        wrap={false}
      />,
    );
    // The key is still the group's: its default (scrolling the panel) is prevented.
    expect(
      fireEvent.keyDown(screen.getByRole("radio", { name: "Max" }), { key: "ArrowRight" }),
    ).toBe(false);
    expect(onChange).not.toHaveBeenCalled();
  });

  /** Given a value no option has, then the first option is the tab stop, so the group can be reached. */
  it("keeps a tab stop when the value matches no option", () => {
    render(
      <SegmentedControl
        labelledBy="x"
        options={PACES}
        value={"paused" as Pace}
        onChange={vi.fn()}
      />,
    );
    expect(screen.getAllByRole("radio").map((radio) => radio.tabIndex)).toEqual([0, -1, -1, -1]);
  });

  /**
   * Given a group that is disabled, with Normal chosen,
   * when it renders and a disabled option is pressed,
   * then every option is disabled, the chosen one is still shown, and nothing is reported.
   */
  it("keeps every option out of reach when disabled", () => {
    const onChange = vi.fn();
    render(
      <>
        <span id="speed-label">Speed</span>
        <SegmentedControl
          labelledBy="speed-label"
          options={PACES}
          value="normal"
          onChange={onChange}
          disabled
        />
      </>,
    );

    for (const radio of screen.getAllByRole("radio")) expect(radio).toBeDisabled();
    // Nothing in it is a Tab stop, so a focus trap does not count it as the last one.
    for (const radio of screen.getAllByRole("radio")) {
      expect(radio).toHaveAttribute("tabindex", "-1");
    }
    expect(screen.getByRole("radio", { name: "Normal" })).toBeChecked();
    fireEvent.click(screen.getByRole("radio", { name: "Fast" }));
    expect(onChange).not.toHaveBeenCalled();
  });
});
