import { fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { expect, it, vi } from "vitest";
import selectors from "../../../../src-tauri/crates/ofm_core/src/generator/testdata/editor-selectors.json";
import { countryName } from "../../../lib/countries";
import { CompetitionForm } from "./CompetitionForm";
import { emptyCompetition, emptyTeam } from "./helpers";
import type { CompetitionDef } from "./types";

vi.mock("../../../services/nationsService", () => ({
  getNationCodes: async () => ["BR", "TR", "ENG"],
}));
vi.mock("../../../services/packageEditorService", () => ({
  previewParticipantCount: vi.fn().mockResolvedValue(null),
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

function choose(name: string, option: string) {
  fireEvent.click(screen.getByRole("combobox", { name }));
  fireEvent.click(screen.getByRole("option", { name: option }));
}

function renderSelector(saved?: string) {
  const save = vi.fn();
  function Host() {
    const [editing, setEditing] = useState<CompetitionDef>(() => {
      const draft = emptyCompetition();
      if (saved) draft.participants = { selector: { kind: "allInCountry", country: saved } };
      return { ...draft, id: "target", name: "Target" };
    });
    return (
      <CompetitionForm
        editing={editing}
        editingIndex={0}
        isBusy={false}
        field={{
          packageType: "patch",
          teams: [{ ...emptyTeam(), id: "team-a", country: saved ? "ZZ" : "BR" }],
          countries: [],
          confederations: [],
          competitions: [editing],
        }}
        onBack={vi.fn()}
        onSave={() => save(editing.participants)}
        updateField={(key, value) => setEditing((current) => ({ ...current, [key]: value }))}
        onAssetError={vi.fn()}
      />
    );
  }
  render(<Host />);
  return save;
}

/** Given a saved custom country, when a patch selects a different base
 * country by code, then both the local choices and the new code are usable. */
it("shows and saves selector countries outside the catalog", async () => {
  const save = renderSelector("OLD");
  const label = "worldEditor.competitionSelectorCountry";
  const trigger = screen.getByRole("button", { name: /worldEditor.competitionSelectorCountry/ });
  expect(trigger).toHaveTextContent("OLD");
  fireEvent.click(trigger);
  expect(await screen.findByRole("option", { name: "ZZ" })).toBeInTheDocument();
  const input = screen.getByRole("combobox", { name: label });
  fireEvent.change(input, { target: { value: "ZED" } });
  fireEvent.keyDown(input, { key: "Enter" });
  expect(trigger).toHaveTextContent("ZED");
  fireEvent.click(screen.getByRole("button", { name: "worldEditor.saveCompetition" }));
  expect(save).toHaveBeenCalledWith({ selector: expect.objectContaining({ country: "ZED" }) });
});

/** Given a custom code that also matches a catalog entry, when searching
 * by code, then the author can still select the exact code from the base. */
it("allows a base country code that is a prefix of a catalog code", async () => {
  const save = renderSelector("OLD");
  fireEvent.click(screen.getByRole("button", { name: /worldEditor.competitionSelectorCountry/ }));
  const input = await screen.findByRole("combobox", {
    name: "worldEditor.competitionSelectorCountry",
  });
  fireEvent.change(input, { target: { value: "EN" } });
  expect(screen.getByRole("option", { name: "England" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("option", { name: "EN" }));
  fireEvent.click(screen.getByRole("button", { name: "worldEditor.saveCompetition" }));
  expect(save).toHaveBeenCalledWith({ selector: expect.objectContaining({ country: "EN" }) });
});

/** Given only Brazilian clubs locally, when each selector is authored and saved,
 * then its fields match the examples accepted by validate_definitions. */
it.each(selectors)("the editor can author every valid selector ($kind)", async (selector) => {
  const save = renderSelector();
  fireEvent.click(screen.getByRole("button", { name: "worldEditor.competitionSelector" }));
  choose("worldEditor.competitionSelectorKind", `worldEditor.selectorKinds.${selector.kind}`);
  if (selector.country) {
    const trigger = screen.getByRole("button", { name: /worldEditor.competitionSelectorCountry/ });
    fireEvent.click(trigger);
    const name = countryName(selector.country, "en");
    fireEvent.click(await screen.findByRole("option", { name }));
    expect(trigger).toHaveTextContent(name);
  }
  function enter(label: string, value: string) {
    fireEvent.change(screen.getByLabelText(label), { target: { value } });
  }
  if (selector.count) enter("worldEditor.competitionSelectorCount", String(selector.count));
  if (selector.region) enter("worldEditor.competitionSelectorRegion", selector.region);
  if (selector.sourceCompetition) {
    enter("worldEditor.competitionSelectorSource", selector.sourceCompetition);
  }
  fireEvent.click(screen.getByRole("button", { name: "worldEditor.saveCompetition" }));
  expect(save).toHaveBeenCalledWith({ selector });
});
