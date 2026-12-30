import { useTranslation } from "react-i18next";
import { useIdSuggestion } from "./useIdSuggestion";
import { LabeledInput } from "./primitives";
import { EntityFormShell } from "./shared";
import type { ConfederationDef } from "./types";

interface ConfederationFormProps {
  editing: ConfederationDef;
  editingIndex: number | null;
  isBusy: boolean;
  onBack: () => void;
  onSave: () => void;
  updateField: <K extends keyof ConfederationDef>(key: K, value: ConfederationDef[K]) => void;
}

export function ConfederationForm({
  editing,
  editingIndex,
  isBusy,
  onBack,
  onSave,
  updateField,
}: ConfederationFormProps) {
  const { t } = useTranslation();
  const suggestion = useIdSuggestion("confederation", editingIndex === null, editing, (id) =>
    updateField("id", id),
  );
  return (
    <EntityFormShell
      title={
        editingIndex === null
          ? t("worldEditor.addConfederation")
          : t("worldEditor.editConfederation")
      }
      onBack={onBack}
      onSave={onSave}
      isBusy={isBusy}
      saveDisabled={!editing.id || !editing.name}
      saveLabel={t("worldEditor.saveConfederation")}
    >
      <LabeledInput
        label={t("worldEditor.confederationId")}
        value={editing.id}
        onChange={suggestion.edit}
        placeholder="europe"
      />
      {suggestion.error}
      <LabeledInput
        label={t("worldEditor.confederationName")}
        value={editing.name}
        onChange={(v) => updateField("name", v)}
        placeholder="Europe"
      />
    </EntityFormShell>
  );
}
