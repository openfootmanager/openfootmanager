import { fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

import { EMPTY_DRAFT } from "./ReportBugModal.helpers";
import { ReportDescribeStep } from "./ReportDescribeStep";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

describe("ReportDescribeStep", () => {
  /** Given a draft, when the frequency changes, then only the pressed choice gets the strong fill. */
  it("moves the selected fill with the reported frequency", () => {
    function Draft() {
      const [draft, setDraft] = useState(EMPTY_DRAFT);
      return (
        <ReportDescribeStep
          draft={draft}
          onDraftChange={(change) => setDraft({ ...draft, ...change })}
          showErrors={false}
          missing={[]}
        />
      );
    }
    render(<Draft />);
    const previous = screen.getByRole("button", { pressed: true });
    const next = screen.getByRole("button", { name: "reportBug.frequency.once" });
    fireEvent.click(next);
    expect(screen.getByRole("button", { pressed: true })).toBe(next);
    expect(next).toHaveClass("bg-selected-fill", "text-on-brand");
    expect(previous).not.toHaveClass("bg-selected-fill");
  });

  /**
   * Given the frequency choice
   * When its buttons render
   * Then each has a focus ring with the offset in both themes
   */
  it("gives the frequency buttons a focus ring offset for light and dark", () => {
    render(
      <ReportDescribeStep
        draft={EMPTY_DRAFT}
        onDraftChange={vi.fn()}
        showErrors={false}
        missing={[]}
      />,
    );

    for (const name of ["everyTime", "sometimes", "once"]) {
      const button = screen.getByRole("button", { name: `reportBug.frequency.${name}` });
      expect(button.className).toContain("focus:ring-offset-2");
      expect(button.className).toContain("dark:focus:ring-offset-navy-800");
    }
  });
});
