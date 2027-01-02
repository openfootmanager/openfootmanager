import { fireEvent, render, screen, within } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

import { WAYS_TO_DELETE } from "../../../test-utils/deleteEntityRow";

import { ConfederationsTab } from "./ConfederationsTab";
import { emptyConfederation } from "./helpers";
import type { ConfederationDef } from "./types";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

function tab(
  rows: ConfederationDef[],
  extra: Partial<React.ComponentProps<typeof ConfederationsTab>> = {},
) {
  return (
    <div data-scroll-container="">
      <ConfederationsTab
        confederations={rows}
        onAdd={() => {}}
        onEdit={() => {}}
        onDelete={() => {}}
        {...extra}
      />
    </div>
  );
}

/** The list over records it can really lose, as the editor owns them. */
function OwnedConfederationsTab({ initial }: { initial: ConfederationDef[] }) {
  const [owned, setOwned] = useState(initial);
  return tab(owned, {
    onDelete: (index) => setOwned((now) => now.filter((_, i) => i !== index)),
  });
}

/** Two confederations of a package still to be repaired. */
const sameIdConfederations = (): ConfederationDef[] =>
  ["Alpha Union", "Beta Union"].map((name) => ({ ...emptyConfederation(), id: "shared", name }));

const threeConfederations = (): ConfederationDef[] =>
  ["Alpha", "Beta", "Gamma"].map((name) => ({
    ...emptyConfederation(),
    id: name.toLowerCase(),
    name: `${name} Union`,
  }));

const row = (name: string) => screen.getByRole("group", { name });

describe("ConfederationsTab", () => {
  /**
   * Given two confederations with the same id
   * When delete is asked on the first, and then confirmed
   * Then only the first asks, and it alone is removed: the second keeps the row it had
   */
  it("asks about and deletes only the first of two confederations with the same id", () => {
    render(<OwnedConfederationsTab initial={sameIdConfederations()} />);
    const first = row("Alpha Union");
    const second = row("Beta Union");

    fireEvent.click(within(first).getByRole("button", { name: "worldEditor.deleteConfederation" }));
    expect(within(second).queryByRole("button", { name: "common.confirmDelete" })).toBeNull();
    fireEvent.click(within(first).getByRole("button", { name: "common.confirmDelete" }));

    expect(screen.queryByRole("group", { name: "Alpha Union" })).not.toBeInTheDocument();
    expect(row("Beta Union")).toBe(second);
  });

  /**
   * Given two confederations with the same id, and a delete asked of the first
   * When an undo removes the first, and the second takes its place in the list
   * Then nothing asks to be confirmed: the question was about the first
   */
  it("does not carry a delete question over to another confederation with the same id", () => {
    const [alpha, beta] = sameIdConfederations();
    const view = render(tab([alpha, beta]));
    fireEvent.click(
      within(row("Alpha Union")).getByRole("button", { name: "worldEditor.deleteConfederation" }),
    );
    expect(screen.getByRole("button", { name: "common.confirmDelete" })).toBeInTheDocument();

    view.rerender(tab([beta]));

    expect(row("Beta Union")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "common.confirmDelete" })).not.toBeInTheDocument();
  });

  /**
   * Given three confederations
   * When the middle one is deleted, with the keyboard or the mouse
   * Then focus is on the row of the one that took its place
   */
  it.each(WAYS_TO_DELETE)(
    "moves focus to the confederation that takes a deleted one's place (%s)",
    async (_, deleteRow) => {
      render(<OwnedConfederationsTab initial={threeConfederations()} />);

      await deleteRow("Beta Union", "worldEditor.deleteConfederation");

      const rows = screen.getAllByRole("listitem");
      expect(rows).toHaveLength(2);
      expect(within(rows[1]).getByRole("group", { name: "Gamma Union" })).toBeInTheDocument();
      expect(rows[1]).toHaveFocus();
    },
  );

  /**
   * Given one confederation
   * When it is deleted, with the keyboard or the mouse
   * Then no row is left and focus is on Add, not lost
   */
  it.each(WAYS_TO_DELETE)(
    "moves focus to Add when the last confederation is deleted (%s)",
    async (_, deleteRow) => {
      render(<OwnedConfederationsTab initial={threeConfederations().slice(0, 1)} />);

      await deleteRow("Alpha Union", "worldEditor.deleteConfederation");

      expect(screen.queryAllByRole("listitem")).toHaveLength(0);
      expect(screen.getByRole("button", { name: "worldEditor.addConfederation" })).toHaveFocus();
    },
  );

  /**
   * Given two confederations with the same id, both listed
   * When the arrow key moves down from the first
   * Then focus is on the second: each is a row of its own
   */
  it("moves between two confederations with the same id with the arrow keys", () => {
    render(tab(sameIdConfederations()));
    const [first, second] = screen.getAllByRole("listitem");
    first.focus();

    fireEvent.keyDown(first, { key: "ArrowDown" });

    expect(within(second).getByRole("group", { name: "Beta Union" })).toBeInTheDocument();
    expect(second).toHaveFocus();
  });

  /**
   * Given three confederations, the second of them open
   * When the list is shown
   * Then its list item announces it as current, once: the row inside does not repeat it,
   * and is the only one highlighted
   */
  it("announces the open confederation once", () => {
    render(tab(threeConfederations(), { selectedIndex: 1 }));

    const list = screen.getByRole("list", { name: "worldEditor.sectionConfederations" });
    const current = within(list).getByRole("listitem", { current: true });
    const openRow = within(current).getByRole("group", { name: "Beta Union" });
    expect(openRow).not.toHaveAttribute("aria-current");
    const highlighted = within(list)
      .getAllByRole("group")
      .filter((row) => row.classList.contains("forced-colors:border-l-4"));
    expect(highlighted).toEqual([openRow]);
  });
});
