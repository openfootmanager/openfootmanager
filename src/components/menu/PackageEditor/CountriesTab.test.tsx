import { fireEvent, render, screen, within } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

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
});
