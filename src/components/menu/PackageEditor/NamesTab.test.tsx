import { fireEvent, render, screen, within } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

import { WAYS_TO_DELETE } from "../../../test-utils/deleteEntityRow";

import { NamesTab } from "./NamesTab";
import { emptyNamesDefinition } from "./helpers";
import type { NamesDefinition } from "./types";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, values?: Record<string, number>) =>
      values ? `${key} ${values.first}/${values.last}` : key,
    i18n: { language: "en" },
  }),
}));

function namesWith(...poolKeys: string[]): NamesDefinition {
  const pools = Object.fromEntries(
    poolKeys.map((key) => [key, { first_names: ["Ana"], last_names: ["Alves"] }]),
  );
  return { ...emptyNamesDefinition(), pools };
}

function tab(names: NamesDefinition, extra: Partial<React.ComponentProps<typeof NamesTab>> = {}) {
  return (
    <div data-scroll-container="">
      <NamesTab names={names} onAdd={() => {}} onEdit={() => {}} onDelete={() => {}} {...extra} />
    </div>
  );
}

/** The list over pools it can really lose, as the editor owns them. */
function OwnedNamesTab({ initial }: { initial: string[] }) {
  const [owned, setOwned] = useState(initial);
  return tab(namesWith(...owned), {
    onDelete: (key) => setOwned((now) => now.filter((other) => other !== key)),
  });
}

describe("NamesTab", () => {
  /**
   * Given three name pools
   * When the middle one is deleted, with the keyboard or the mouse
   * Then focus is on the row of the one that took its place
   */
  it.each(WAYS_TO_DELETE)(
    "moves focus to the pool that takes a deleted one's place (%s)",
    async (_, deleteRow) => {
      render(<OwnedNamesTab initial={["alpha", "beta", "gamma"]} />);

      await deleteRow("beta", "worldEditor.deletePool");

      const rows = screen.getAllByRole("listitem");
      expect(rows).toHaveLength(2);
      expect(within(rows[1]).getByRole("group", { name: "gamma" })).toBeInTheDocument();
      expect(rows[1]).toHaveFocus();
    },
  );

  /**
   * Given one name pool
   * When it is deleted, with the keyboard or the mouse
   * Then no row is left and focus is on Add, not lost
   */
  it.each(WAYS_TO_DELETE)(
    "moves focus to Add when the last pool is deleted (%s)",
    async (_, deleteRow) => {
      render(<OwnedNamesTab initial={["alpha"]} />);

      await deleteRow("alpha", "worldEditor.deletePool");

      expect(screen.queryAllByRole("listitem")).toHaveLength(0);
      expect(screen.getByRole("button", { name: "worldEditor.addPool" })).toHaveFocus();
    },
  );

  /**
   * Given a pool with two first names and three last names
   * When the list is shown
   * Then the row says so with a translated text
   */
  it("shows how many first and last names a pool has", () => {
    const names = namesWith("alpha");
    names.pools.alpha = {
      first_names: ["Ana", "Rui"],
      last_names: ["Alves", "Costa", "Dias"],
    };
    render(tab(names));

    const pool = screen.getByRole("group", { name: "alpha" });
    expect(within(pool).getByText("worldEditor.poolNameCounts 2/3")).toBeInTheDocument();
  });

  /**
   * Given three name pools, the second of them open
   * When the list is shown
   * Then its list item announces it as current, once: the row inside does not repeat it,
   * and is the only one highlighted
   */
  it("announces the open pool once", () => {
    render(tab(namesWith("alpha", "beta", "gamma"), { selectedKey: "beta" }));

    const list = screen.getByRole("list", { name: "worldEditor.sectionNames" });
    const current = within(list).getByRole("listitem", { current: true });
    const openRow = within(current).getByRole("group", { name: "beta" });
    expect(openRow).not.toHaveAttribute("aria-current");
    const highlighted = within(list)
      .getAllByRole("group")
      .filter((row) => row.classList.contains("forced-colors:border-l-4"));
    expect(highlighted).toEqual([openRow]);
  });

  /**
   * Given three name pools, and the keyboard focus on the second row
   * When Enter is pressed
   * Then the second pool is opened, by its key
   */
  it("opens the focused pool with Enter", () => {
    const onSelect = vi.fn();
    render(tab(namesWith("alpha", "beta", "gamma"), { onSelect }));
    const second = screen.getAllByRole("listitem")[1];
    second.focus();

    fireEvent.keyDown(second, { key: "Enter" });

    expect(onSelect.mock.calls).toEqual([["beta"]]);
  });
});
