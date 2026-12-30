import { fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

import { suggestPackageId } from "../../../services/packageEditorService";
import { StaffForm } from "./StaffForm";
import { emptyStaff } from "./helpers";
import type { StaffDef } from "./types";

vi.mock("../../../services/packageEditorService", () => ({ suggestPackageId: vi.fn() }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    // Echo the key back so a test can name the string it expects without
    // depending on the English wording, which translators may change. Both
    // default forms i18next accepts are honoured, since the shared controls
    // this form renders use the bare-string one.
    t: (key: string, opts?: string | { defaultValue?: string }) =>
      typeof opts === "string" ? opts : (opts?.defaultValue ?? key),
    i18n: { language: "en" },
  }),
}));

function renderForm(staff: Partial<StaffDef> = {}, updateField = vi.fn()) {
  render(
    <StaffForm
      editing={{ ...emptyStaff(), ...staff }}
      editingIndex={0}
      isBusy={false}
      teams={[]}
      onBack={() => {}}
      onSave={() => {}}
      updateField={updateField}
    />,
  );
}

describe("StaffForm", () => {
  /** Given an existing staff record without an id, when editing the project,
   * then its author can still save work in progress before validation. */
  it("keeps existing staff drafts editable without an id", () => {
    renderForm({ firstName: "東京", id: "" });
    expect(screen.getByRole("button", { name: "worldEditor.saveStaff" })).toBeEnabled();
  });

  /** Given a new staff member, when the name yields no id,
   * then Save stays disabled until the author supplies one. */
  it("requires an id before saving a new staff member", async () => {
    function Host() {
      const [editing, setEditing] = useState(emptyStaff);
      return (
        <StaffForm
          editing={editing}
          editingIndex={null}
          isBusy={false}
          onBack={vi.fn()}
          onSave={vi.fn()}
          updateField={(key, value) => setEditing((current) => ({ ...current, [key]: value }))}
        />
      );
    }
    render(<Host />);
    vi.mocked(suggestPackageId).mockResolvedValueOnce("");
    fireEvent.change(screen.getByRole("textbox", { name: "worldEditor.staffFirstName" }), {
      target: { value: "東京" },
    });
    expect(await screen.findByRole("alert")).toHaveTextContent("worldEditor.idSuggestionFailed");
    const save = screen.getByRole("button", { name: "worldEditor.saveStaff" });
    expect(save).toBeDisabled();
    fireEvent.change(screen.getByRole("textbox", { name: "worldEditor.staffId" }), {
      target: { value: "tokyo-coach" },
    });
    expect(save).toBeEnabled();
  });

  it("explains that a club's manager comes from its assistant manager", () => {
    // There is no `manager` schema. A club's manager is built at world start
    // from its `AssistantManager` staff member (ofm_core `ai_hiring.rs`), and
    // nothing in the editor said so — authors reasonably read "Asst. Manager"
    // as the wrong slot and concluded managers could not be authored at all.
    renderForm({ role: "AssistantManager" });

    fireEvent.click(screen.getByRole("button", { name: "worldEditor.helpLabel" }));

    expect(screen.getByText("worldEditor.staffRoleHelp")).toBeInTheDocument();
  });

  it("captions the nationality picker once", () => {
    // CountryCombobox renders its own caption, so the form's extra <label>
    // printed "Nationality" twice above the same control.
    renderForm();

    expect(screen.getAllByText("worldEditor.staffNationality")).toHaveLength(1);
  });

  it("takes a date of birth through the same picker the player form uses", () => {
    // Staff were the last field in the app on a native <input type="date">,
    // which renders in the browser's locale, not the game's.
    renderForm({ dateOfBirth: "1978-05-27" });

    // By accessible name, not placeholder: the placeholder is "DD"/"YYYY"
    // decoration and would pass even with the spoken name missing.
    expect(screen.getByRole("textbox", { name: "date.dayLabel" })).toHaveValue("27");
    expect(screen.getByRole("textbox", { name: "date.yearLabel" })).toHaveValue("1978");
  });

  it("keeps the date of birth caption attached to the three controls under it", () => {
    // The native input it replaced was named by its <label htmlFor>. Three
    // controls cannot be, so the caption has to name the group instead —
    // otherwise a screen reader announces a day, a month and a year that
    // belong to nothing.
    renderForm({ dateOfBirth: "1978-05-27" });

    const field = screen.getByRole("group", { name: "worldEditor.staffDateOfBirth" });

    expect(field).toContainElement(screen.getByRole("textbox", { name: "date.dayLabel" }));
    expect(field).toContainElement(screen.getByRole("textbox", { name: "date.yearLabel" }));
  });

  /**
   * Given a staff member authored with a known-as name
   * When the form opens
   * Then the known-as field shows it, apart from the real first name.
   */
  it("shows the staff member's known-as name", () => {
    renderForm({ firstName: "Marcos", lastName: "Evangelista", knownAs: "Cafu" });

    expect(screen.getByLabelText("worldEditor.staffKnownAs")).toHaveValue("Cafu");
    expect(screen.getByLabelText("worldEditor.staffFirstName")).toHaveValue("Marcos");
  });

  /**
   * Given a modder who types a known-as name
   * When the field changes
   * Then it is stored as `knownAs`, leaving the real name alone.
   */
  it("stores what is typed as knownAs", () => {
    const updateField = vi.fn();
    renderForm({}, updateField);

    fireEvent.change(screen.getByLabelText("worldEditor.staffKnownAs"), {
      target: { value: "Cafu" },
    });

    expect(updateField).toHaveBeenCalledWith("knownAs", "Cafu");
  });

  /**
   * Given a staff member with a known-as name
   * When the modder clears the field
   * Then knownAs becomes null, so the package omits it and the full name shows again.
   */
  it("stores an emptied known-as field as null", () => {
    const updateField = vi.fn();
    renderForm({ knownAs: "Cafu" }, updateField);

    fireEvent.change(screen.getByLabelText("worldEditor.staffKnownAs"), { target: { value: "" } });

    expect(updateField).toHaveBeenCalledWith("knownAs", null);
  });
});
