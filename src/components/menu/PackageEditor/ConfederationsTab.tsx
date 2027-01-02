import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { EntityListShell, EntityRow } from "./shared";
import type { ConfederationDef } from "./types";
import { entityRowKey, repeatedIds } from "./helpers";

interface ConfederationsTabProps {
  confederations: ConfederationDef[];
  onAdd: () => void;
  onEdit: (index: number) => void;
  onDelete: (index: number) => void;
  onDuplicate?: (index: number) => void;
  selectedIndex?: number | null;
  onSelect?: (index: number) => void;
}

export function ConfederationsTab({
  confederations,
  onAdd,
  onEdit,
  onDelete,
  onDuplicate,
  selectedIndex,
  onSelect,
}: ConfederationsTabProps) {
  const { t } = useTranslation();
  const repeated = useMemo(() => repeatedIds(confederations), [confederations]);
  return (
    <EntityListShell
      addLabel={t("worldEditor.addConfederation")}
      onAdd={onAdd}
      emptyLabel={t("worldEditor.noConfederations")}
      isEmpty={confederations.length === 0}
    >
      {confederations.map((conf, i) => (
        <EntityRow
          key={entityRowKey(conf, repeated)}
          title={conf.name || conf.id}
          subtitle={conf.name ? conf.id : undefined}
          onEdit={() => onEdit(i)}
          onDelete={() => onDelete(i)}
          onDuplicate={onDuplicate ? () => onDuplicate(i) : undefined}
          duplicateLabel={t("worldEditor.duplicateEntity")}
          editLabel={t("worldEditor.editConfederation")}
          deleteLabel={t("worldEditor.deleteConfederation")}
          isSelected={selectedIndex === i}
          onClick={onSelect ? () => onSelect(i) : undefined}
        />
      ))}
    </EntityListShell>
  );
}
