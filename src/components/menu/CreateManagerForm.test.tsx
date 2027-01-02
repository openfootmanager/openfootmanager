import { render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import CreateManagerForm from "./CreateManagerForm";

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

const errors = {
  firstName: "Enter a first name",
  lastName: "Enter a last name",
  startYear: "Enter a later year",
  startPhase: "Choose a start phase",
  nationality: "Choose a country",
};

function managerForm(formErrors: Partial<typeof errors> = {}, dobError: string | null = null) {
  return (
    <CreateManagerForm
      formData={{
        firstName: "",
        lastName: "",
        dob: "",
        startYear: "2026",
        startPhase: "seasonStart",
        nationality: "",
      }}
      formErrors={formErrors}
      dobError={dobError}
      profiles={[]}
      onChange={vi.fn()}
      onClearError={vi.fn()}
      onClose={vi.fn()}
      onSelectProfile={vi.fn()}
      onDeleteProfile={vi.fn()}
      onSubmit={vi.fn()}
    />
  );
}

describe("CreateManagerForm", () => {
  /**
   * Given a form with several errors
   * When a field is read by its label and then corrected
   * Then it reports only its own error and drops both error attributes when cleared.
   */
  it.each([
    {
      field: "first name",
      role: "textbox",
      name: "createManager.firstName",
      error: errors.firstName,
    },
    { field: "last name", role: "textbox", name: "createManager.lastName", error: errors.lastName },
    {
      field: "start year",
      role: "textbox",
      name: "createManager.startYear",
      error: errors.startYear,
    },
    {
      field: "start phase",
      role: "combobox",
      name: "createManager.startPhase",
      error: errors.startPhase,
    },
    {
      field: "nationality",
      role: "button",
      name: "createManager.countryOfOrigin createManager.selectCountry",
      error: errors.nationality,
    },
  ])(
    "describes the $field error only while the field is invalid",
    async ({ role, name, error }) => {
      const { rerender } = render(managerForm(errors, "Enter a birth date"));
      const invalid = await screen.findByRole(role, { name });
      expect(invalid).toHaveProperty("labels.length", 1);
      expect(invalid).toBeInvalid();
      expect(invalid).toHaveAccessibleDescription(error);

      rerender(managerForm());
      const cleared = screen.getByRole(role, { name });
      expect(cleared).not.toBeInvalid();
      expect(cleared).not.toHaveAccessibleDescription();
      expect(cleared).not.toHaveAttribute("aria-invalid");
      expect(cleared).not.toHaveAttribute("aria-describedby");
    },
  );

  /**
   * Given a date of birth with an error
   * When its day, month or year is read, and the date is then corrected
   * Then each of them, not only the group around them, is described by the error until it clears.
   */
  it("describes the date of birth error on the day, the month and the year", () => {
    const { rerender } = render(managerForm({}, "Enter a birth date"));
    const date = within(screen.getByRole("group", { name: "createManager.dob" }));
    const [day, year] = ["date.dayLabel", "date.yearLabel"].map((name) =>
      date.getByRole("textbox", { name }),
    );
    const month = date.getByRole("button", { name: "date.month" });
    for (const control of [day, month, year]) {
      expect(control).toHaveAccessibleDescription("Enter a birth date");
      expect(control).toHaveAttribute("aria-invalid", "true");
    }

    rerender(managerForm());
    for (const control of [day, month, year]) {
      expect(control).not.toHaveAccessibleDescription();
      expect(control).not.toHaveAttribute("aria-invalid");
    }
  });

  /**
   * Given the career wizard's manager step, whose close control is an icon alone
   * When it is looked up by what a screen reader announces
   * Then it is named (the translated "Close") and shows a focus ring.
   */
  it("names its close control and gives it a focus ring", () => {
    render(managerForm());

    expect(screen.getByRole("button", { name: "common.close" })).toHaveClass(
      "focus-visible:ring-focus",
    );
  });
});
