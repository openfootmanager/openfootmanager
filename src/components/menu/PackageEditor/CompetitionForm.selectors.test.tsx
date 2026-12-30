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
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

function choose(name: string, option: string) {
  fireEvent.click(screen.getByRole("combobox", { name }));
  fireEvent.click(screen.getByRole("option", { name: option }));
}

/** Given only Brazilian clubs locally, when each selector is authored and saved,
 * then its fields match the examples accepted by validate_definitions. */
it.each(selectors)("the_editor_can_author_every_valid_selector ($kind)", async (selector) => {
  const save = vi.fn();
  function Host() {
    const [editing, setEditing] = useState<CompetitionDef>({
      ...emptyCompetition(),
      id: "target",
      name: "Target",
    });
    return (
      <CompetitionForm
        editing={editing}
        editingIndex={0}
        isBusy={false}
        teams={[{ ...emptyTeam(), id: "team-a", country: "BR" }]}
        onBack={vi.fn()}
        onSave={() => save(editing.participants)}
        updateField={(key, value) => setEditing((current) => ({ ...current, [key]: value }))}
        onAssetError={vi.fn()}
      />
    );
  }
  render(<Host />);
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
