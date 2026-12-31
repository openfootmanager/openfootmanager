import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { Switch } from "./Switch";

describe("Switch", () => {
  /** Given an enabled switch, when it is off, then the thumb contrasts with an unfilled track. */
  it("shows the thumb on the button face when off", () => {
    render(<Switch label="Auto-save" checked={false} onChange={vi.fn()} />);
    const track = screen.getByRole("switch", { name: "Auto-save" });
    expect(track).toHaveClass(
      "forced-colors:forced-color-adjust-none",
      "forced-colors:border",
      "forced-colors:border-[ButtonText]",
      "forced-colors:bg-[ButtonFace]",
    );
    expect(track).not.toHaveClass("forced-colors:bg-[Highlight]");
    expect(track.firstElementChild).toHaveClass(
      "forced-colors:bg-[ButtonText]",
      "forced-colors:-ml-px",
    );
  });

  /** Given an enabled switch, when it is on, then the track also marks the change of state. */
  it("highlights the track when on", () => {
    render(<Switch label="Auto-save" checked onChange={vi.fn()} />);
    const track = screen.getByRole("switch", { name: "Auto-save" });
    expect(track).toHaveClass("forced-colors:bg-[Highlight]", "forced-colors:border");
    expect(track).not.toHaveClass("forced-colors:bg-[ButtonFace]");
    expect(track.firstElementChild).toHaveClass(
      "forced-colors:bg-[HighlightText]",
      "forced-colors:-ml-px",
    );
  });

  /** Given a disabled switch, when it is off, then the border and thumb use the disabled colour. */
  it("uses GrayText for the disabled thumb when off", () => {
    render(<Switch label="Auto-save" checked={false} disabled onChange={vi.fn()} />);
    const track = screen.getByRole("switch", { name: "Auto-save" });
    expect(track).toHaveClass("forced-colors:border-[GrayText]", "forced-colors:bg-[ButtonFace]");
    expect(track.firstElementChild).toHaveClass("forced-colors:bg-[GrayText]");
  });

  /** Given a disabled switch, when it is on, then the disabled colour fills the track. */
  it("uses GrayText for the disabled track when on", () => {
    render(<Switch label="Auto-save" checked disabled onChange={vi.fn()} />);
    const track = screen.getByRole("switch", { name: "Auto-save" });
    expect(track).toHaveClass("forced-colors:border-[GrayText]", "forced-colors:bg-[GrayText]");
    expect(track.firstElementChild).toHaveClass("forced-colors:bg-[ButtonFace]");
  });

  /** Given a custom track fill, when focused, then the outside outline has a system colour. */
  it("keeps the contrast theme focus outline outside the track", () => {
    render(<Switch label="Auto-save" checked onChange={vi.fn()} />);
    expect(screen.getByRole("switch", { name: "Auto-save" })).toHaveClass(
      "focus:outline-hidden",
      "forced-colors:focus-visible:outline-[ButtonText]",
      "forced-colors:focus-visible:outline-offset-2",
    );
  });

  /**
   * Given a switch that cannot be changed, with the text that says why beside it
   * When a screen reader reaches it
   * Then the reason is its description, read after its name.
   */
  it("is described by the text that says why it is locked", () => {
    render(
      <>
        <p id="home">Europe</p>
        <p id="why">Home</p>
        <Switch labelledBy="home" describedBy="why" checked disabled onChange={vi.fn()} />
      </>,
    );
    expect(screen.getByRole("switch", { name: "Europe" })).toHaveAccessibleDescription("Home");
  });

  /**
   * Given a setting that is on, named by its visible label
   * When a screen reader reaches it
   * Then it is a switch with that name, announced as on.
   */
  it("is a switch named by its label and says whether it is on", () => {
    render(
      <>
        <p id="hc">High contrast</p>
        <Switch labelledBy="hc" checked onChange={vi.fn()} />
      </>,
    );
    expect(screen.getByRole("switch", { name: "High contrast" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
  });

  /** Given a switch with no visible label beside it, then it can be named by a label instead. */
  it("can be named by a label", () => {
    render(<Switch label="Auto-save" checked={false} onChange={vi.fn()} />);
    expect(screen.getByRole("switch", { name: "Auto-save" })).toHaveAttribute(
      "aria-checked",
      "false",
    );
  });

  /**
   * Given a switch that is off
   * When the player activates it (a click; Space and Enter activate a button the same way)
   * Then it asks to be on.
   */
  it("asks for the other state when activated", () => {
    const onChange = vi.fn();
    render(<Switch label="Auto-save" checked={false} onChange={onChange} />);
    fireEvent.click(screen.getByRole("switch", { name: "Auto-save" }));
    expect(onChange).toHaveBeenCalledWith(true);
  });

  /** Given a disabled switch, then it says so and asks for nothing. */
  it("asks for nothing while disabled", () => {
    const onChange = vi.fn();
    render(<Switch label="Auto-save" checked onChange={onChange} disabled />);
    const control = screen.getByRole("switch", { name: "Auto-save" });
    expect(control).toBeDisabled();
    fireEvent.click(control);
    expect(onChange).not.toHaveBeenCalled();
  });

  /** Given keyboard focus, then the switch draws the one focus ring every control shares. */
  it("draws the shared focus ring", () => {
    render(<Switch label="Auto-save" checked={false} onChange={vi.fn()} />);
    expect(screen.getByRole("switch")).toHaveClass(
      "focus-visible:ring-2",
      "focus-visible:ring-focus",
      "focus-visible:ring-offset-2",
      "focus-visible:ring-offset-page",
    );
  });
});
