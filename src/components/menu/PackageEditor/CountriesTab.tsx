import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { EntityListShell, EntityRow, EntityRowList } from "./shared";
import type { CountryDef } from "./types";
import { entityRowKey, repeatedIds } from "./helpers";

interface CountriesTabProps {
  countries: CountryDef[];
  onAdd: () => void;
  onEdit: (index: number) => void;
  onDelete: (index: number) => void;
  onDuplicate?: (index: number) => void;
  selectedIndex?: number | null;
  onSelect?: (index: number) => void;
}

export function CountriesTab({
  countries,
  onAdd,
  onEdit,
  onDelete,
  onDuplicate,
  selectedIndex,
  onSelect,
}: CountriesTabProps) {
  const { t } = useTranslation();
  const repeated = useMemo(() => repeatedIds(countries), [countries]);
  const rows = useMemo(() => countries.map((country, i) => ({ country, i })), [countries]);
  return (
    <EntityListShell
      addLabel={t("worldEditor.addCountry")}
      onAdd={onAdd}
      emptyLabel={t("worldEditor.noCountries")}
      isEmpty={countries.length === 0}
    >
      <EntityRowList
        rows={rows}
        itemKey={({ country }) => entityRowKey(country, repeated)}
        label={t("worldEditor.sectionCountries")}
        selectedIndex={selectedIndex}
        onSelect={onSelect}
        renderRow={({ country, i }) => (
          <EntityRow
            title={country.name || country.id}
            subtitle={[country.name ? country.id : undefined, country.confederation]
              .filter(Boolean)
              .join(" · ")}
            onEdit={() => onEdit(i)}
            onDelete={() => onDelete(i)}
            onDuplicate={onDuplicate ? () => onDuplicate(i) : undefined}
            duplicateLabel={t("worldEditor.duplicateEntity")}
            editLabel={t("worldEditor.editCountry")}
            deleteLabel={t("worldEditor.deleteCountry")}
            inVirtualList
            isSelected={selectedIndex === i}
            onClick={onSelect ? () => onSelect(i) : undefined}
          />
        )}
      />
    </EntityListShell>
  );
}
