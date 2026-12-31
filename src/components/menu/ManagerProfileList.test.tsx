import { render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import ManagerProfileList from "./ManagerProfileList";

vi.mock("react-i18next", () => ({ useTranslation: () => ({ t: (key: string) => key }) }));

/** Given two profiles, when the second is selected, then its button and dot identify it. */
it("marks the loaded manager without marking the delete action", () => {
  render(
    <ManagerProfileList
      profiles={["Ada", "Ben"].map((name) => ({
        id: name,
        first_name: name,
        last_name: "Smith",
        nationality: "GB",
        date_of_birth: "1980-03-04",
        created_at: "2026-01-01",
        last_used_at: null,
      }))}
      selectedProfileId="Ben"
      onSelect={vi.fn()}
      onDelete={vi.fn()}
    />,
  );
  const selected = screen.getByRole("button", { name: /Ben Smith/, pressed: true });
  const idle = screen.getByRole("button", { name: /Ada Smith/, pressed: false });
  expect(selected.lastElementChild).toHaveClass("visible", "forced-colors:bg-[Highlight]");
  expect(idle.lastElementChild).toHaveClass("invisible");
  const deletes = screen.getAllByRole("button", { name: "menu.delete" });
  expect(deletes).toHaveLength(2);
  for (const button of deletes) expect(button).not.toHaveAttribute("aria-pressed");
});
