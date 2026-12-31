import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import { CountryCombobox } from "./CountryCombobox";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));
vi.mock("../../services/nationsService", () => ({
  getNationCodes: async () => ["AR", "BR"],
}));

/** Given a chosen country, when the keyboard moves away, then its tick stays without a second fill. */
it("moves the contrast highlight independently of the current country tick", async () => {
  render(<CountryCombobox label="Country" value="AR" onChange={vi.fn()} />);
  fireEvent.mouseDown(screen.getByRole("button", { name: /^Country/ }));
  const search = await screen.findByRole("combobox", { name: "Country" });
  const current = screen.getByRole("option", { name: "Argentina" });
  expect(current).toHaveClass("forced-colors:bg-[Highlight]", "forced-colors:**:text-inherit!");
  fireEvent.keyDown(search, { key: "ArrowDown" });
  const next = screen.getByRole("option", { name: "Brazil" });
  expect(search).toHaveAttribute("aria-activedescendant", next.id);
  expect(current).not.toHaveClass("forced-colors:bg-[Highlight]");
  expect(next).toHaveClass("forced-colors:bg-[Highlight]", "forced-colors:text-[HighlightText]");
  expect(current).toHaveClass(
    "forced-colors:hover:bg-[ButtonFace]",
    "forced-colors:text-[ButtonText]",
  );
  expect(current.querySelector("svg.lucide-check")).toBeInTheDocument();
});
