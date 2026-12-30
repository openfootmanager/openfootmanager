import { render, screen } from "@testing-library/react";
import { beforeAll, describe, expect, it, vi } from "vitest";
import { i18nReady } from "../../i18n";

import { ConditionMeter } from "./ConditionMeter";

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string) => ({ "common.condition": "Condition" })[key] ?? key,
  }),
}));

// The band's word is the backend's key, resolved through the real locale.
beforeAll(async () => {
  await i18nReady;
});

describe("ConditionMeter", () => {
  /**
   * Given a player's condition and the backend's band for it
   * When it is drawn
   * Then it shows the band's word in the band's tone, beside a condition bar and the percentage.
   */
  it("shows the band's word in its tone beside the bar and the percentage", () => {
    render(
      <ConditionMeter
        value={64}
        status={{ band: "Tiring", label_key: "be.condition.tiring", tone: "fair" }}
      />,
    );
    expect(screen.getByText("Tiring")).toHaveClass("text-tone-fair");
    // The word is the band's non-colour signal, so a long one ("Cansándose") is never cut short.
    expect(screen.getByText("Tiring")).not.toHaveClass("truncate");
    expect(screen.getByText("Tiring")).toHaveClass("whitespace-nowrap");
    const bar = screen.getByRole("progressbar", { name: "Condition" });
    expect(bar).toHaveAttribute("aria-valuenow", "64");
    expect(bar.firstElementChild).toHaveClass("bg-tone-fair-solid");
    // The number as table C draws it, without "%"; the bar already gives it to a screen reader.
    expect(screen.getByText("64")).toHaveAttribute("aria-hidden", "true");
    expect(screen.queryByText("64%")).toBeNull();
  });

  /**
   * Given a condition whose band the backend hasn't sent yet (the squad's projection not fetched)
   * When it is drawn
   * Then the bar is neutral and no word is guessed from the number.
   */
  it("draws a neutral bar and no word without the backend's band", () => {
    const { container } = render(<ConditionMeter value={30} status={null} />);
    // No band word at all, not just not "Critical": only the number is drawn as text.
    expect(container.textContent).toBe("30");
    const bar = screen.getByRole("progressbar", { name: "Condition" });
    expect(bar).toHaveClass("bg-line");
    expect(bar.firstElementChild).toHaveClass("bg-fg-subtle");
    expect(screen.getByText("30")).toBeInTheDocument();
  });

  /**
   * Given a table that hides the bar where it is short of room
   * When the meter is drawn with that class for its bar, and without one
   * Then the class lands on the bar's wrapper in the first, and the default fixed width in the second.
   */
  it("gives the bar's wrapper the class it is passed, and a fixed width by default", () => {
    const status = { band: "Tiring", label_key: "be.condition.tiring", tone: "fair" } as const;
    const { rerender } = render(
      <ConditionMeter value={64} status={status} barClassName="w-11 @max-[27rem]:hidden" />,
    );
    const wrapper = screen.getByRole("progressbar", { name: "Condition" }).parentElement;
    expect(wrapper).toHaveClass("w-11", "@max-[27rem]:hidden");

    rerender(<ConditionMeter value={64} status={status} />);
    const byDefault = screen.getByRole("progressbar", { name: "Condition" }).parentElement;
    expect(byDefault).toHaveClass("w-11");
    expect(byDefault).not.toHaveClass("@max-[27rem]:hidden");
  });
});
