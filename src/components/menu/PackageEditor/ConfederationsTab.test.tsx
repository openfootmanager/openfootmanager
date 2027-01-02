import { fireEvent, render, screen, within } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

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
});
