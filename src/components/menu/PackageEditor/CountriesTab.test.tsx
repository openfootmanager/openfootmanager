import { fireEvent, render, screen, within } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

import { WAYS_TO_DELETE } from "../../../test-utils/deleteEntityRow";

import { CountriesTab } from "./CountriesTab";
import { emptyCountry } from "./helpers";
import type { CountryDef } from "./types";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

function tab(rows: CountryDef[], extra: Partial<React.ComponentProps<typeof CountriesTab>> = {}) {
  return (
    <div data-scroll-container="">
      <CountriesTab
        countries={rows}
        onAdd={() => {}}
        onEdit={() => {}}
        onDelete={() => {}}
        {...extra}
      />
    </div>
  );
}

/** The list over records it can really lose, as the editor owns them. */
function OwnedCountriesTab({ initial }: { initial: CountryDef[] }) {
  const [owned, setOwned] = useState(initial);
  return tab(owned, {
    onDelete: (index) => setOwned((now) => now.filter((_, i) => i !== index)),
  });
}

/** Two countries of a package still to be repaired. */
const sameIdCountries = (): CountryDef[] =>
  ["Alpha Land", "Beta Land"].map((name) => ({ ...emptyCountry(), id: "shared", name }));

const threeCountries = (): CountryDef[] =>
  ["Alpha", "Beta", "Gamma"].map((name) => ({
    ...emptyCountry(),
    id: name.toLowerCase(),
    name: `${name} Land`,
  }));

const row = (name: string) => screen.getByRole("group", { name });

describe("CountriesTab", () => {
  /**
   * Given two countries with the same id
   * When delete is asked on the first, and then confirmed
   * Then only the first asks, and it alone is removed: the second keeps the row it had
   */
  it("asks about and deletes only the first of two countries with the same id", () => {
    render(<OwnedCountriesTab initial={sameIdCountries()} />);
    const first = row("Alpha Land");
    const second = row("Beta Land");

    fireEvent.click(within(first).getByRole("button", { name: "worldEditor.deleteCountry" }));
    expect(within(second).queryByRole("button", { name: "common.confirmDelete" })).toBeNull();
    fireEvent.click(within(first).getByRole("button", { name: "common.confirmDelete" }));

    expect(screen.queryByRole("group", { name: "Alpha Land" })).not.toBeInTheDocument();
    expect(row("Beta Land")).toBe(second);
  });

  /**
   * Given two countries with the same id, and a delete asked of the first
   * When an undo removes the first, and the second takes its place in the list
   * Then nothing asks to be confirmed: the question was about the first
   */
  it("does not carry a delete question over to another country with the same id", () => {
    const [alpha, beta] = sameIdCountries();
    const view = render(tab([alpha, beta]));
    fireEvent.click(
      within(row("Alpha Land")).getByRole("button", { name: "worldEditor.deleteCountry" }),
    );
    expect(screen.getByRole("button", { name: "common.confirmDelete" })).toBeInTheDocument();

    view.rerender(tab([beta]));

    expect(row("Beta Land")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "common.confirmDelete" })).not.toBeInTheDocument();
  });

  /**
   * Given three countries
   * When the middle one is deleted, with the keyboard or the mouse
   * Then focus is on the row of the one that took its place
   */
  it.each(WAYS_TO_DELETE)(
    "moves focus to the country that takes a deleted one's place (%s)",
    async (_, deleteRow) => {
      render(<OwnedCountriesTab initial={threeCountries()} />);

      await deleteRow("Beta Land", "worldEditor.deleteCountry");

      const rows = screen.getAllByRole("listitem");
      expect(rows).toHaveLength(2);
      expect(within(rows[1]).getByRole("group", { name: "Gamma Land" })).toBeInTheDocument();
      expect(rows[1]).toHaveFocus();
    },
  );

  /**
   * Given one country
   * When it is deleted, with the keyboard or the mouse
   * Then no row is left and focus is on Add, not lost
   */
  it.each(WAYS_TO_DELETE)(
    "moves focus to Add when the last country is deleted (%s)",
    async (_, deleteRow) => {
      render(<OwnedCountriesTab initial={threeCountries().slice(0, 1)} />);

      await deleteRow("Alpha Land", "worldEditor.deleteCountry");

      expect(screen.queryAllByRole("listitem")).toHaveLength(0);
      expect(screen.getByRole("button", { name: "worldEditor.addCountry" })).toHaveFocus();
    },
  );

  /**
   * Given two countries with the same id, both listed
   * When the arrow key moves down from the first
   * Then focus is on the second: each is a row of its own
   */
  it("moves between two countries with the same id with the arrow keys", () => {
    render(tab(sameIdCountries()));
    const [first, second] = screen.getAllByRole("listitem");
    first.focus();

    fireEvent.keyDown(first, { key: "ArrowDown" });

    expect(within(second).getByRole("group", { name: "Beta Land" })).toBeInTheDocument();
    expect(second).toHaveFocus();
  });

  /**
   * Given three countries, the second of them open
   * When the list is shown
   * Then its list item announces it as current, once: the row inside does not repeat it,
   * and is the only one highlighted
   */
  it("announces the open country once", () => {
    render(tab(threeCountries(), { selectedIndex: 1 }));

    const list = screen.getByRole("list", { name: "worldEditor.sectionCountries" });
    const current = within(list).getByRole("listitem", { current: true });
    const openRow = within(current).getByRole("group", { name: "Beta Land" });
    expect(openRow).not.toHaveAttribute("aria-current");
    const highlighted = within(list)
      .getAllByRole("group")
      .filter((row) => row.classList.contains("forced-colors:border-l-4"));
    expect(highlighted).toEqual([openRow]);
  });
});
