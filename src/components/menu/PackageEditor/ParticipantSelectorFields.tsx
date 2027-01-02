import { useId } from "react";
import { useTranslation } from "react-i18next";
import { SELECTOR_KIND_FIELDS } from "../../../store/generated/PackageRules";
import { Checkbox } from "../../ui/Checkbox";
import { CountryCombobox } from "../../ui/CountryCombobox";
import { SELECTOR_KINDS, WIRE_MAX, parseOptionalWhole } from "./helpers";
import { LabeledInput, LabeledSelect, labelClass } from "./primitives";
import type { CompetitionDef, ConfederationDef, SelectorKind, SelectorSpec } from "./types";

type SelectorField = (typeof SELECTOR_KIND_FIELDS)[SelectorKind][number];

interface ParticipantSelectorFieldsProps {
  selector: SelectorSpec;
  countryCodes: string[];
  confederations: readonly ConfederationDef[];
  /** The competitions whose clubs this one can leave out: the package's others. */
  otherCompetitions: readonly CompetitionDef[];
  /** The exclusions the form opened with. They stay listed, so one can be unticked and ticked again. */
  savedExclusions: readonly string[];
  onChange: (patch: Partial<SelectorSpec>) => void;
}

/**
 * The rule that picks a competition's clubs, with a control for each field its kind reads. A value
 * the package carries in any other field is kept, and validation says that the kind ignores it.
 */
export function ParticipantSelectorFields({
  selector,
  countryCodes,
  confederations,
  otherCompetitions,
  savedExclusions,
  onChange,
}: ParticipantSelectorFieldsProps) {
  const { t } = useTranslation();
  const readFields: readonly SelectorField[] = SELECTOR_KIND_FIELDS[selector.kind];

  const kindLabels: Record<string, string> = {
    topByReputation: t("worldEditor.selectorKinds.topByReputation"),
    allInCountry: t("worldEditor.selectorKinds.allInCountry"),
    allInRegion: t("worldEditor.selectorKinds.allInRegion"),
    championsOf: t("worldEditor.selectorKinds.championsOf"),
  };
  const regionLabels = Object.fromEntries([
    ["", "—"],
    ...confederations.map(({ id, name }) => [id, `${name} (${id})`]),
  ]);

  return (
    <div className="flex flex-col gap-3">
      <LabeledSelect
        label={t("worldEditor.competitionSelectorKind")}
        value={selector.kind}
        options={SELECTOR_KINDS}
        optionLabels={kindLabels}
        onChange={(v) => onChange({ kind: v as SelectorKind })}
        help={t("worldEditor.help.selectorKind")}
      />
      {readFields.includes("country") && (
        <CountryCombobox
          label={t("worldEditor.competitionSelectorCountry")}
          customCodes={countryCodes}
          value={selector.country ?? ""}
          onChange={(country) => onChange({ country: country || undefined })}
        />
      )}
      {readFields.includes("region") &&
        (confederations.length > 0 ? (
          <LabeledSelect
            label={t("worldEditor.competitionSelectorRegion")}
            value={selector.region ?? ""}
            options={["", ...confederations.map(({ id }) => id)]}
            optionLabels={regionLabels}
            onChange={(v) => onChange({ region: v || undefined })}
          />
        ) : (
          <LabeledInput
            label={t("worldEditor.competitionSelectorRegion")}
            value={selector.region ?? ""}
            onChange={(v) => onChange({ region: v || undefined })}
            placeholder="europe"
          />
        ))}
      {readFields.includes("sourceCompetition") && (
        <LabeledInput
          label={t("worldEditor.competitionSelectorSource")}
          value={selector.sourceCompetition ?? ""}
          onChange={(v) => onChange({ sourceCompetition: v || undefined })}
          placeholder="premier-league"
          help={t("worldEditor.help.selectorSource")}
        />
      )}
      {readFields.includes("count") && (
        <LabeledInput
          label={t("worldEditor.competitionSelectorCount")}
          value={selector.count?.toString() ?? ""}
          type="number"
          onChange={(v) => onChange({ count: parseOptionalWhole(v, WIRE_MAX.u32) ?? undefined })}
        />
      )}
      {readFields.includes("excludeCompetitions") && (
        <ExcludedCompetitions
          excluded={selector.excludeCompetitions ?? []}
          competitions={otherCompetitions}
          saved={savedExclusions}
          onChange={(excludeCompetitions) => onChange({ excludeCompetitions })}
        />
      )}
    </div>
  );
}

interface ExcludedCompetitionsProps {
  excluded: readonly string[];
  competitions: readonly CompetitionDef[];
  saved: readonly string[];
  onChange: (excluded: string[]) => void;
}

function ExcludedCompetitions({
  excluded,
  competitions,
  saved,
  onChange,
}: ExcludedCompetitionsProps) {
  const { t } = useTranslation();
  const groupId = useId();
  // Two competitions can share a name, so each shows its id too.
  const labels = new Map(competitions.map(({ id, name }) => [id, name ? `${name} (${id})` : id]));
  // An id the package lists but does not define, such as a competition of the base a patch sits on.
  for (const id of saved) if (!labels.has(id)) labels.set(id, id);
  if (labels.size === 0) return null;

  function toggle(id: string, isExcluded: boolean) {
    onChange(isExcluded ? [...excluded, id] : excluded.filter((other) => other !== id));
  }

  return (
    <fieldset className="flex flex-col gap-1">
      <legend className={labelClass}>{t("worldEditor.competitionSelectorExclude")}</legend>
      <div className="flex max-h-48 flex-col gap-2 overflow-y-auto p-1">
        {[...labels].map(([id, label]) => (
          <div key={id} className="flex items-center gap-2">
            <Checkbox
              id={`${groupId}-${id}`}
              checked={excluded.includes(id)}
              onChange={(event) => toggle(id, event.target.checked)}
              aria-label={label}
            />
            <label htmlFor={`${groupId}-${id}`} className="text-body text-fg">
              {label}
            </label>
          </div>
        ))}
      </div>
    </fieldset>
  );
}
