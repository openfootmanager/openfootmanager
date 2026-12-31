import { fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

import { TabPanel, Tabs, type TabItem } from "./Tabs";

const TABS: TabItem[] = [
  { id: "players", label: "Players", count: 3915 },
  { id: "list", label: "My list", count: 8 },
  { id: "offers", label: "Offers" },
];

function Harness({ look }: { look?: "underline" | "segmented" }) {
  const [selected, setSelected] = useState("players");
  return (
    <>
      <Tabs
        idPrefix="market"
        label="Transfer market"
        tabs={TABS}
        selectedId={selected}
        onSelect={setSelected}
        look={look}
      />
      {TABS.map((tab) => (
        <TabPanel key={tab.id} idPrefix="market" tabId={tab.id} hidden={tab.id !== selected}>
          {tab.id} content
        </TabPanel>
      ))}
    </>
  );
}

describe("Tabs", () => {
  /** Given segmented tabs, when colours are forced, then the chosen tab and its count stand out. */
  it("highlights the chosen segmented tab and keeps its count readable", () => {
    render(<Harness look="segmented" />);
    expect(screen.getByRole("tab", { name: "Players 3915" })).toHaveClass(
      "forced-colors:bg-[Highlight]",
      "forced-colors:text-[HighlightText]",
      "forced-colors:**:text-inherit!",
      "forced-colors:focus-visible:outline-current",
    );
    expect(screen.getByRole("tab", { name: "Offers" })).toHaveClass(
      "forced-colors:bg-[ButtonFace]",
    );
  });

  /** Given underline tabs, when selection moves, then only the chosen border stays visible. */
  it("moves the single contrast underline with the selection", () => {
    render(<Harness />);
    const first = screen.getByRole("tab", { name: "Players 3915" });
    first.focus();
    fireEvent.keyDown(first, { key: "End" });
    const offers = screen.getByRole("tab", { name: "Offers" });
    expect(offers).toHaveFocus();
    expect(offers).toHaveClass(
      "forced-colors:border-b-[Highlight]",
      "forced-colors:focus-visible:outline-current",
    );
    for (const other of [first, screen.getByRole("tab", { name: "My list 8" })]) {
      expect(other).toHaveClass("forced-colors:forced-color-adjust-none", "border-transparent");
      expect(other).not.toHaveClass("forced-colors:border-b-[Highlight]");
    }
  });

  /**
   * Given three tabs with the first selected,
   * when they render,
   * then there is one named tablist, the first tab is selected and alone in the tab order.
   */
  it("renders a named tablist with the selected tab alone in the tab order", () => {
    render(<Harness />);
    expect(screen.getByRole("tablist", { name: "Transfer market" })).toBeInTheDocument();
    const tabs = screen.getAllByRole("tab");
    expect(tabs).toHaveLength(3);
    expect(tabs.map((tab) => tab.getAttribute("aria-selected"))).toEqual([
      "true",
      "false",
      "false",
    ]);
    expect(tabs.map((tab) => tab.tabIndex)).toEqual([0, -1, -1]);
  });

  /** Given a tab with a count, then the count is shown and is part of the tab's name. */
  it("shows a count as part of the tab's name", () => {
    render(<Harness />);
    expect(screen.getByRole("tab", { name: "Players 3915" })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Offers" })).toBeInTheDocument();
  });

  /** Given the tabs, when one is clicked, then onSelect gets its id. */
  it("selects a tab on click", () => {
    const onSelect = vi.fn();
    render(<Tabs idPrefix="t" label="Tabs" tabs={TABS} selectedId="players" onSelect={onSelect} />);
    fireEvent.click(screen.getByRole("tab", { name: /Offers/ }));
    expect(onSelect).toHaveBeenCalledWith("offers");
  });

  /**
   * Given the first tab focused,
   * when the arrow keys, Home and End are pressed,
   * then selection and focus move with them, wrapping at both ends.
   */
  it("moves selection and focus with the arrow keys, Home and End", () => {
    render(<Harness />);
    const first = screen.getByRole("tab", { name: /Players/ });
    first.focus();

    fireEvent.keyDown(first, { key: "ArrowRight" });
    const second = screen.getByRole("tab", { name: /My list/ });
    expect(second).toHaveAttribute("aria-selected", "true");
    expect(second).toHaveFocus();

    fireEvent.keyDown(second, { key: "End" });
    const last = screen.getByRole("tab", { name: /Offers/ });
    expect(last).toHaveFocus();

    fireEvent.keyDown(last, { key: "ArrowRight" });
    expect(screen.getByRole("tab", { name: /Players/ })).toHaveFocus();

    fireEvent.keyDown(screen.getByRole("tab", { name: /Players/ }), { key: "ArrowLeft" });
    expect(screen.getByRole("tab", { name: /Offers/ })).toHaveAttribute("aria-selected", "true");

    fireEvent.keyDown(screen.getByRole("tab", { name: /Offers/ }), { key: "Home" });
    expect(screen.getByRole("tab", { name: /Players/ })).toHaveFocus();
  });

  /**
   * Given a tab and its panel,
   * then the tab controls the panel and the panel is labelled by the tab, and only the selected
   * panel is shown.
   */
  it("ties each tab to its panel", () => {
    render(<Harness />);
    const tab = screen.getByRole("tab", { name: /Players/ });
    const panel = screen.getByRole("tabpanel", { name: /Players/ });
    expect(tab).toHaveAttribute("aria-controls", panel.id);
    expect(panel).toHaveTextContent("players content");
    expect(screen.queryByText("offers content")).not.toBeVisible();
  });

  /**
   * Given a panel that opens with plain text,
   * then the panel itself is in the tab order, so the keyboard can reach its content.
   */
  it("puts the panel in the tab order", () => {
    render(<Harness />);
    expect(screen.getByRole("tabpanel", { name: /Players/ })).toHaveAttribute("tabindex", "0");
  });

  /** Given the segmented look, then the semantics and keyboard are the same as underline. */
  it("keeps the same semantics in the segmented look", () => {
    render(<Harness look="segmented" />);
    const first = screen.getByRole("tab", { name: /Players/ });
    first.focus();
    fireEvent.keyDown(first, { key: "ArrowRight" });
    expect(screen.getByRole("tab", { name: /My list/ })).toHaveAttribute("aria-selected", "true");
  });

  /**
   * Given more tabs than fit (long German labels at extra-large scale),
   * when they render,
   * then the tablist scrolls inside its own box and may shrink, and no label breaks or squeezes,
   * so the page never scrolls sideways. jsdom has no layout: the page harness measures it.
   */
  it("scrolls a long tablist inside its own box", () => {
    render(<Harness />);
    const tablist = screen.getByRole("tablist");
    expect(tablist).toHaveClass("overflow-x-auto", "min-w-0");
    for (const tab of screen.getAllByRole("tab")) {
      expect(tab).toHaveClass("shrink-0", "whitespace-nowrap");
    }
  });

  /**
   * Given a selection made with the keyboard,
   * when the selected tab changes,
   * then the tablist scrolls just enough to show it, and the page doesn't move.
   */
  it("scrolls the tablist, never the page, to show the newly selected tab", () => {
    const windowScroll = vi.spyOn(window, "scrollTo").mockImplementation(() => {});
    const scrollIntoView = vi.fn();
    Element.prototype.scrollIntoView = scrollIntoView;
    render(<Harness />);
    // jsdom has no layout: give the tablist a 200px view and the last tab a place past it.
    const list = screen.getByRole("tablist");
    Object.defineProperty(list, "clientWidth", { value: 200 });
    Object.defineProperty(list, "scrollLeft", { value: 0, writable: true });
    const offers = screen.getByRole("tab", { name: /Offers/ });
    Object.defineProperty(offers, "offsetLeft", { value: 300 });
    Object.defineProperty(offers, "offsetWidth", { value: 80 });
    expect(list.scrollLeft).toBe(0);

    const first = screen.getByRole("tab", { name: /Players/ });
    first.focus();
    fireEvent.keyDown(first, { key: "End" });
    expect(list.scrollLeft).toBe(180);

    fireEvent.keyDown(offers, { key: "Home" });
    expect(list.scrollLeft).toBe(0);
    expect(scrollIntoView).not.toHaveBeenCalled();
    expect(windowScroll).not.toHaveBeenCalled();
    windowScroll.mockRestore();
  });

  /**
   * Given a selected id that no tab has,
   * when the tabs render,
   * then the first tab takes the tab stop, so the tablist can still be reached.
   */
  it("keeps a tab stop when the selected id matches no tab", () => {
    render(<Tabs idPrefix="t" label="Tabs" tabs={TABS} selectedId="gone" onSelect={vi.fn()} />);
    expect(screen.getAllByRole("tab").map((tab) => tab.tabIndex)).toEqual([0, -1, -1]);
  });

  /** Given the underline look, then the selected tab's underline is the selected colour (5.48:1). */
  it("underlines the selected tab in the selected colour", () => {
    render(<Harness />);
    expect(screen.getByRole("tab", { name: /Players/ })).toHaveClass("border-selected");
  });
});
