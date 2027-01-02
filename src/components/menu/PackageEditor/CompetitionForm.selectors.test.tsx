import { fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { expect, it, vi } from "vitest";
import selectors from "../../../../src-tauri/crates/ofm_core/src/generator/testdata/editor-selectors.json";
import { countryName } from "../../../lib/countries";
import { CompetitionForm } from "./CompetitionForm";
import { emptyCompetition, emptyTeam } from "./helpers";
import type { CompetitionDef, SelectorSpec } from "./types";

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

function renderSelector(saved?: SelectorSpec, others: CompetitionDef[] = []) {
  const save = vi.fn();
  function Host() {
    const [editing, setEditing] = useState<CompetitionDef>(() => {
      const draft = emptyCompetition();
      if (saved) draft.participants = { selector: saved };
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
          competitions: [editing, ...others],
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
  const save = renderSelector({ kind: "allInCountry", country: "OLD" });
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
  const save = renderSelector({ kind: "allInCountry", country: "OLD" });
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

/** Given a selector of each kind, when its controls are shown, then the count and the exclusions are
 * there only for the kinds the game reads them for. */
it.each([
  { kind: "topByReputation", hasCount: true, hasExclusions: true },
  { kind: "allInCountry", hasCount: false, hasExclusions: true },
  { kind: "allInRegion", hasCount: false, hasExclusions: true },
  { kind: "championsOf", hasCount: true, hasExclusions: false },
] as const)("shows the controls $kind reads", ({ kind, hasCount, hasExclusions }) => {
  renderSelector({ kind }, [{ ...emptyCompetition(), id: "cup-a", name: "Cup A" }]);

  const count = screen.queryByRole("spinbutton", { name: "worldEditor.competitionSelectorCount" });
  const exclusions = screen.queryByRole("group", {
    name: "worldEditor.competitionSelectorExclude",
  });
  expect(count !== null).toBe(hasCount);
  expect(exclusions !== null).toBe(hasExclusions);
});

/** Given a count the package gives to a kind that ignores it, when the author changes the country
 * and saves, then the count is still in the selector. */
it("keeps a value the kind does not read", async () => {
  const save = renderSelector({ kind: "allInCountry", country: "OLD", count: 4 });
  fireEvent.click(screen.getByRole("button", { name: /worldEditor.competitionSelectorCountry/ }));
  fireEvent.click(await screen.findByRole("option", { name: "ZZ" }));
  fireEvent.click(screen.getByRole("button", { name: "worldEditor.saveCompetition" }));

  expect(save).toHaveBeenCalledWith({
    selector: { kind: "allInCountry", country: "ZZ", count: 4 },
  });
});

/** Given a number typed for the clubs, when the author saves, then the whole number it means is
 * saved, and one no package can hold becomes the nearest that it can. */
it.each([
  { typed: "1e2", count: 100 },
  { typed: "-1", count: 0 },
  { typed: "4.6", count: 5 },
  { typed: "99999999999", count: 4_294_967_295 },
])("saves $typed clubs as $count", ({ typed, count }) => {
  const save = renderSelector({ kind: "championsOf", sourceCompetition: "cup-a" });
  const input = screen.getByRole("spinbutton", { name: "worldEditor.competitionSelectorCount" });
  fireEvent.change(input, { target: { value: typed } });
  fireEvent.click(screen.getByRole("button", { name: "worldEditor.saveCompetition" }));

  expect(save).toHaveBeenCalledWith({ selector: expect.objectContaining({ count }) });
});

/** Given a negative number typed for the clubs, when the author then picks a kind without that
 * control and saves, then the number left behind is one a package can hold. */
it("leaves no number behind that cannot be saved", () => {
  const save = renderSelector({ kind: "topByReputation", country: "TR", count: 4 });
  const input = screen.getByRole("spinbutton", { name: "worldEditor.competitionSelectorCount" });
  fireEvent.change(input, { target: { value: "-1" } });
  choose("worldEditor.competitionSelectorKind", "worldEditor.selectorKinds.allInCountry");
  fireEvent.click(screen.getByRole("button", { name: "worldEditor.saveCompetition" }));

  expect(save).toHaveBeenCalledWith({
    selector: { kind: "allInCountry", country: "TR", count: 0 },
  });
});

/** Given a count, when the author clears it and saves, then the selector has none. */
it("drops a cleared number", () => {
  const save = renderSelector({ kind: "championsOf", sourceCompetition: "cup-a", count: 4 });
  const input = screen.getByRole("spinbutton", { name: "worldEditor.competitionSelectorCount" });
  fireEvent.change(input, { target: { value: "" } });
  fireEvent.click(screen.getByRole("button", { name: "worldEditor.saveCompetition" }));

  expect(save).toHaveBeenCalledWith({
    selector: { kind: "championsOf", sourceCompetition: "cup-a" },
  });
});

/** Given a selector that leaves out a competition of its base, when the author ticks one of the
 * package's own and then unticks the first, then only the ticked one is saved. */
it("leaves out the clubs of the ticked competitions", () => {
  const save = renderSelector(
    { kind: "allInCountry", country: "TR", excludeCompetitions: ["base-cup"] },
    [{ ...emptyCompetition(), id: "cup-a", name: "Cup A" }],
  );
  const base = screen.getByRole("checkbox", { name: "base-cup" });
  expect(base).toBeChecked();
  expect(screen.queryByRole("checkbox", { name: "Target (target)" })).not.toBeInTheDocument();

  fireEvent.click(screen.getByRole("checkbox", { name: "Cup A (cup-a)" }));
  fireEvent.click(base);
  fireEvent.click(screen.getByRole("button", { name: "worldEditor.saveCompetition" }));

  expect(save).toHaveBeenCalledWith({
    selector: { kind: "allInCountry", country: "TR", excludeCompetitions: ["cup-a"] },
  });
});

/** Given an excluded competition of the base, when the author focuses it and unticks it, then its
 * checkbox keeps the focus and can be ticked again. */
it("keeps an unticked competition of the base listed and focused", () => {
  const save = renderSelector({
    kind: "allInCountry",
    country: "TR",
    excludeCompetitions: ["base-cup"],
  });
  const base = screen.getByRole("checkbox", { name: "base-cup" });
  base.focus();
  fireEvent.click(base);

  expect(screen.getByRole("checkbox", { name: "base-cup" })).toHaveFocus();
  expect(base).not.toBeChecked();

  fireEvent.click(base);
  fireEvent.click(screen.getByRole("button", { name: "worldEditor.saveCompetition" }));
  expect(save).toHaveBeenCalledWith({
    selector: { kind: "allInCountry", country: "TR", excludeCompetitions: ["base-cup"] },
  });
});

/** Given an unticked competition of the base, when the author changes the rule to a kind without
 * exclusions and back, then it is still listed. */
it("lists an unticked competition of the base after a change of kind", () => {
  renderSelector({ kind: "allInCountry", country: "TR", excludeCompetitions: ["base-cup"] });
  fireEvent.click(screen.getByRole("checkbox", { name: "base-cup" }));
  choose("worldEditor.competitionSelectorKind", "worldEditor.selectorKinds.championsOf");
  choose("worldEditor.competitionSelectorKind", "worldEditor.selectorKinds.allInCountry");

  expect(screen.getByRole("checkbox", { name: "base-cup" })).not.toBeChecked();
});

/** Given two competitions with one name, when the author ticks the second, then it is the one left
 * out. */
it("tells competitions with the same name apart", () => {
  const save = renderSelector({ kind: "allInCountry", country: "TR" }, [
    { ...emptyCompetition(), id: "cup-a", name: "Cup" },
    { ...emptyCompetition(), id: "cup-b", name: "Cup" },
  ]);
  fireEvent.click(screen.getByRole("checkbox", { name: "Cup (cup-b)" }));
  fireEvent.click(screen.getByRole("button", { name: "worldEditor.saveCompetition" }));

  expect(save).toHaveBeenCalledWith({
    selector: { kind: "allInCountry", country: "TR", excludeCompetitions: ["cup-b"] },
  });
});
