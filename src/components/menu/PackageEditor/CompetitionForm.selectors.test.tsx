import { fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { expect, it, vi } from "vitest";
import selectors from "../../../../src-tauri/crates/ofm_core/src/generator/testdata/editor-selectors.json";
import { CompetitionForm } from "./CompetitionForm";
import { emptyCompetition, emptyTeam } from "./helpers";
import type { CompetitionDef } from "./types";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

function choose(name: string, option: string) {
  fireEvent.click(screen.getByRole("combobox", { name }));
  fireEvent.click(screen.getByRole("option", { name: option }));
}

/** Given a blank participant list, when each selector is authored and saved,
 * then its fields match the examples accepted by validate_definitions. */
it.each(selectors)("the_editor_can_author_every_valid_selector ($kind)", (selector) => {
  const save = vi.fn();
  const hasTeams = selector.kind === "topByReputation";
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
        teams={hasTeams ? [{ ...emptyTeam(), id: "team-a", country: "TR" }] : []}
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
  const country = "worldEditor.competitionSelectorCountry";
  if (selector.country && hasTeams) choose(country, selector.country);
  else if (selector.country) {
    fireEvent.change(screen.getByRole("textbox", { name: country }), {
      target: { value: selector.country },
    });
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
