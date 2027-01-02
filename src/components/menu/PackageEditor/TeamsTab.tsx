import { foldForSearch } from "../../../lib/searchText";
import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Search } from "lucide-react";
import { GeneratedCrest } from "../../ui/GeneratedCrest";
import { useAssetDataUrl } from "../../../hooks/useAssetDataUrl";
import {
  EntityListFooter,
  EntityListShell,
  EntityRow,
  EntityRowList,
  ExportCsvButton,
} from "./shared";
import type { TeamDef } from "./types";
import { entityRowKey, repeatedIds } from "./helpers";
import { teamDisplayName } from "./entityList.helpers";

interface TeamsTabProps {
  teams: TeamDef[];
  projectDir?: string;
  onAdd: () => void;
  onEdit: (index: number) => void;
  onDelete: (index: number) => void;
  onDuplicate?: (index: number) => void;
  onExportCsv?: () => void;
  selectedIndex?: number | null;
  onSelect?: (index: number) => void;
}

function TeamBadge({ team, projectDir }: { team: TeamDef; projectDir?: string }) {
  const logoUrl = useAssetDataUrl(team.logo, projectDir);

  if (logoUrl) {
    return (
      <img
        src={logoUrl}
        alt=""
        className="w-9 h-9 rounded-lg object-contain border border-gray-200 dark:border-navy-600 bg-white dark:bg-navy-700 flex-shrink-0"
      />
    );
  }
  return (
    <GeneratedCrest
      name={teamDisplayName(team)}
      label={team.shortName || team.name?.slice(0, 3) || "?"}
      colors={team.colors}
      className="w-9 h-9"
    />
  );
}

export function TeamsTab({
  teams,
  projectDir,
  onAdd,
  onEdit,
  onDelete,
  onDuplicate,
  onExportCsv,
  selectedIndex,
  onSelect,
}: TeamsTabProps) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");

  const repeated = useMemo(() => repeatedIds(teams), [teams]);
  const rows = useMemo(() => teams.map((team, i) => ({ team, i })), [teams]);
  const filtered = useMemo(() => {
    const q = foldForSearch(query.trim());
    if (!q) {
      return rows;
    }
    return rows.filter(
      ({ team }) =>
        foldForSearch(team.name).includes(q) ||
        foldForSearch(team.city).includes(q) ||
        foldForSearch(team.country).includes(q) ||
        foldForSearch(team.id).includes(q),
    );
  }, [rows, query]);
  function handleQueryChange(next: string) {
    setQuery(next);
  }

  return (
    <EntityListShell
      addLabel={t("worldEditor.addTeam")}
      onAdd={onAdd}
      emptyLabel={t("worldEditor.noTeams")}
      isEmpty={teams.length === 0}
      searchSlot={
        (teams.length > 0 || onExportCsv) && (
          <div className="flex items-center gap-2">
            {teams.length > 0 && (
              <div className="relative flex-1">
                <Search className="absolute left-2.5 top-1/2 -translate-y-1/2 w-3.5 h-3.5 text-gray-400 dark:text-gray-500 pointer-events-none" />
                <input
                  type="text"
                  value={query}
                  onChange={(e) => handleQueryChange(e.target.value)}
                  aria-label={t("worldEditor.searchTeams")}
                  placeholder={t("worldEditor.searchTeams")}
                  className="w-full pl-8 pr-3 py-1.5 text-xs rounded-lg border border-gray-200 dark:border-navy-600 bg-white dark:bg-navy-700 text-gray-900 dark:text-white placeholder-gray-400 dark:placeholder-gray-500 focus:outline-hidden focus:ring-2 focus:ring-primary-400 transition"
                />
              </div>
            )}
            {onExportCsv && <ExportCsvButton onClick={onExportCsv} />}
          </div>
        )
      }
      footerSlot={<EntityListFooter matches={filtered.length} hasRecords={teams.length > 0} />}
    >
      <EntityRowList
        rows={filtered}
        itemKey={({ team }) => entityRowKey(team, repeated)}
        label={t("worldEditor.sectionTeams")}
        selectedIndex={selectedIndex}
        resetKey={query}
        onSelect={onSelect}
        renderRow={({ team, i }) => (
          <EntityRow
            title={teamDisplayName(team)}
            subtitle={[team.city, team.country].filter(Boolean).join(" · ")}
            badge={<TeamBadge team={team} projectDir={projectDir} />}
            onEdit={() => onEdit(i)}
            onDelete={() => onDelete(i)}
            onDuplicate={onDuplicate ? () => onDuplicate(i) : undefined}
            duplicateLabel={t("worldEditor.duplicateEntity")}
            editLabel={t("worldEditor.editTeam")}
            deleteLabel={t("worldEditor.deleteTeam")}
            inVirtualList
            isSelected={selectedIndex === i}
            onClick={onSelect ? () => onSelect(i) : undefined}
          />
        )}
      />
    </EntityListShell>
  );
}
