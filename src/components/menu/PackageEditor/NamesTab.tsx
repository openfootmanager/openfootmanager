import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { EntityListShell, EntityRow, EntityRowList } from "./shared";
import type { NamesDefinition } from "./types";

interface NamesTabProps {
  names: NamesDefinition;
  onAdd: () => void;
  onEdit: (key: string) => void;
  onDelete: (key: string) => void;
  selectedKey?: string | null;
  onSelect?: (key: string) => void;
}

export function NamesTab({ names, onAdd, onEdit, onDelete, selectedKey, onSelect }: NamesTabProps) {
  const { t } = useTranslation();
  const rows = useMemo(
    () => Object.entries(names.pools).map(([key, pool], i) => ({ key, pool, i })),
    [names.pools],
  );
  return (
    <EntityListShell
      addLabel={t("worldEditor.addPool")}
      onAdd={onAdd}
      emptyLabel={t("worldEditor.noPools")}
      isEmpty={rows.length === 0}
    >
      <EntityRowList
        rows={rows}
        itemKey={({ key }) => key}
        label={t("worldEditor.sectionNames")}
        selectedIndex={rows.findIndex(({ key }) => key === selectedKey)}
        onSelect={onSelect ? (i) => onSelect(rows[i].key) : undefined}
        renderRow={({ key, pool }) => (
          <EntityRow
            title={key}
            subtitle={t("worldEditor.poolNameCounts", {
              first: pool.first_names.length,
              last: pool.last_names.length,
            })}
            onEdit={() => onEdit(key)}
            onDelete={() => onDelete(key)}
            editLabel={t("worldEditor.editPool")}
            deleteLabel={t("worldEditor.deletePool")}
            inVirtualList
            isSelected={selectedKey === key}
            onClick={onSelect ? () => onSelect(key) : undefined}
          />
        )}
      />
    </EntityListShell>
  );
}
