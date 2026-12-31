import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { ViewSwitch } from "./ViewSwitch";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

describe("ViewSwitch", () => {
  /** Given the cards view, when colours are forced, then both icons follow their option's ink. */
  it("keeps the view icons in the same colour as their labels", () => {
    render(<ViewSwitch value="cards" onChange={vi.fn()} />);
    const cards = screen.getByRole("radio", { name: "common.listViewCards" });
    const table = screen.getByRole("radio", { name: "common.listViewTable" });
    expect(cards).toHaveClass(
      "forced-colors:text-[HighlightText]",
      "forced-colors:**:text-inherit!",
    );
    expect(table).toHaveClass("forced-colors:text-[ButtonText]", "forced-colors:**:text-inherit!");
  });

  /**
   * Given a list shown as a table
   * When a screen reader reaches the switch above it
   * Then it is a radio group named for what it does, with Table chosen and Cards beside it.
   */
  it("is a named choice between table and cards, on the current view", () => {
    render(<ViewSwitch value="table" onChange={vi.fn()} />);
    expect(screen.getByRole("radiogroup", { name: "common.listViewLabel" })).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "common.listViewTable" })).toBeChecked();
    expect(screen.getByRole("radio", { name: "common.listViewCards" })).not.toBeChecked();
  });

  /** Given the table view, when the player picks Cards, then the switch asks for cards. */
  it("asks for the other view", () => {
    const onChange = vi.fn();
    render(<ViewSwitch value="table" onChange={onChange} />);
    fireEvent.click(screen.getByRole("radio", { name: "common.listViewCards" }));
    expect(onChange).toHaveBeenCalledWith("cards");
  });
});
