import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { Checkbox } from "./Checkbox";

function forcedFills(box: Element | null) {
  return Array.from(box?.classList ?? []).filter((name) => name.startsWith("forced-colors:bg-"));
}

describe("Checkbox", () => {
  /** Given an empty box, when colours are forced, then only the border marks the box. */
  it("leaves the unchecked box unfilled in contrast themes", () => {
    render(<Checkbox checked={false} onChange={vi.fn()} aria-label="Select all" />);
    const box = screen.getByRole("checkbox", { name: "Select all" }).nextElementSibling;
    expect(box).toHaveClass(
      "forced-colors:forced-color-adjust-none",
      "forced-colors:border-[ButtonText]!",
    );
    expect(forcedFills(box)).toEqual(["forced-colors:bg-[ButtonFace]!"]);
    expect(box).toBeEmptyDOMElement();
  });

  /** Given a checked box, when colours are forced, then the tick uses the highlight's text colour. */
  it("draws the tick in HighlightText on Highlight", () => {
    render(<Checkbox checked onChange={vi.fn()} aria-label="Select all" />);
    const box = screen.getByRole("checkbox", { name: "Select all" }).nextElementSibling;
    expect(forcedFills(box)).toEqual(["forced-colors:bg-[Highlight]!"]);
    expect(box?.querySelector("svg")).toHaveClass(
      "lucide-check",
      "forced-colors:forced-color-adjust-none",
      "forced-colors:text-[HighlightText]",
    );
  });

  /** Given a partly checked box, when colours are forced, then the dash contrasts with its fill. */
  it("draws the dash in ButtonFace on ButtonText", () => {
    render(<Checkbox checked={false} indeterminate onChange={vi.fn()} aria-label="Select all" />);
    const box = screen.getByRole("checkbox", { name: "Select all" }).nextElementSibling;
    expect(forcedFills(box)).toEqual(["forced-colors:bg-[ButtonText]!"]);
    expect(box?.querySelector("svg")).toHaveClass(
      "lucide-minus",
      "forced-colors:forced-color-adjust-none",
      "forced-colors:text-[ButtonFace]",
    );
  });

  /** Given a hidden input, when it receives focus, then the visible box gets the outline. */
  it("keeps the contrast theme focus outline on the visible box", () => {
    render(<Checkbox checked onChange={vi.fn()} aria-label="Select all" />);
    const box = screen.getByRole("checkbox", { name: "Select all" }).nextElementSibling;
    expect(box).toHaveClass(
      "peer-focus:outline-hidden",
      "forced-colors:peer-focus-visible:outline-[ButtonText]",
    );
  });

  /** Given a disabled box, when colours are forced, then the border and any mark use GrayText. */
  it.each([
    { state: "unchecked", checked: false, indeterminate: false },
    { state: "checked", checked: true, indeterminate: false },
    { state: "partly checked", checked: false, indeterminate: true },
  ])("uses GrayText for a disabled $state box", ({ checked, indeterminate }) => {
    render(
      <Checkbox
        checked={checked}
        indeterminate={indeterminate}
        disabled
        onChange={vi.fn()}
        aria-label="Select all"
      />,
    );
    const box = screen.getByRole("checkbox", { name: "Select all" }).nextElementSibling;
    expect(box).toHaveClass("forced-colors:border-[GrayText]!");
    expect(forcedFills(box)).toEqual(["forced-colors:bg-[ButtonFace]!"]);
    if (checked || indeterminate) {
      expect(box?.querySelector("svg")).toHaveClass("forced-colors:text-[GrayText]");
    } else {
      expect(box).toBeEmptyDOMElement();
    }
  });

  it("renders unchecked with no checkmark icon", () => {
    render(<Checkbox checked={false} onChange={vi.fn()} aria-label="Select item" />);

    expect(screen.getByRole("checkbox", { name: "Select item" })).not.toBeChecked();
    expect(document.querySelector("svg")).not.toBeInTheDocument();
  });

  it("renders checked with a checkmark icon", () => {
    render(<Checkbox checked={true} onChange={vi.fn()} aria-label="Select item" />);

    expect(screen.getByRole("checkbox", { name: "Select item" })).toBeChecked();
    expect(document.querySelector("svg")).toBeInTheDocument();
  });

  it("calls onChange when clicked", () => {
    const onChange = vi.fn();

    render(<Checkbox checked={false} onChange={onChange} aria-label="Select item" />);

    fireEvent.click(screen.getByRole("checkbox", { name: "Select item" }));

    expect(onChange).toHaveBeenCalledTimes(1);
  });

  it("is disabled when the disabled prop is set", () => {
    render(<Checkbox checked={false} onChange={vi.fn()} disabled aria-label="Select item" />);

    expect(screen.getByRole("checkbox", { name: "Select item" })).toBeDisabled();
  });

  it("forwards data-testid to the hidden input", () => {
    render(
      <Checkbox
        checked={false}
        onChange={vi.fn()}
        aria-label="Select item"
        data-testid="my-checkbox"
      />,
    );

    expect(screen.getByTestId("my-checkbox")).toBeInTheDocument();
  });

  /**
   * Given visible text that explains what ticking the box means,
   * when the checkbox points at it with aria-describedby,
   * then a screen reader announces that text as the input's description.
   */
  it("forwards aria-describedby to the hidden input", () => {
    render(
      <>
        <Checkbox
          checked={false}
          onChange={vi.fn()}
          aria-label="Send these files"
          aria-describedby="consent-desc"
        />
        <p id="consent-desc">I have reviewed the list.</p>
      </>,
    );

    expect(screen.getByRole("checkbox", { name: "Send these files" })).toHaveAccessibleDescription(
      "I have reviewed the list.",
    );
  });

  it("exposes a mixed state to the native input and assistive technology", () => {
    render(<Checkbox checked={false} indeterminate onChange={vi.fn()} aria-label="Select item" />);

    const input = screen.getByRole("checkbox", { name: "Select item" }) as HTMLInputElement;
    expect(input.indeterminate).toBe(true);
    expect(input).toBePartiallyChecked();
    expect(document.querySelector("svg")).toBeInTheDocument();
  });

  it("is not mixed by default", () => {
    render(<Checkbox checked={false} onChange={vi.fn()} aria-label="Select item" />);

    const input = screen.getByRole("checkbox", { name: "Select item" }) as HTMLInputElement;
    expect(input.indeterminate).toBe(false);
    expect(input).not.toBePartiallyChecked();
  });
});
