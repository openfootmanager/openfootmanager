import { foldForSearch } from "../../../lib/searchText";
import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Search } from "lucide-react";
import { EntityListFooter, EntityListShell, EntityRow, EntityRowList } from "./shared";
import { buildTeamNameMap } from "./entityList.helpers";
import type { StaffDef, TeamDef } from "./types";
import { entityRowKey, repeatedIds } from "./helpers";

const ROLE_COLOR: Record<string, string> = {
  AssistantManager: "bg-purple-600",
  Coach: "bg-blue-600",
  Scout: "bg-amber-600",
  Physio: "bg-green-600",
};

const ROLE_ABBR: Record<string, string> = {
  AssistantManager: "AM",
  Coach: "CO",
  Scout: "SC",
  Physio: "PH",
};

interface StaffTabProps {
  staff: StaffDef[];
  teams?: TeamDef[];
  onAdd: () => void;
  onEdit: (index: number) => void;
  onDelete: (index: number) => void;
  onDuplicate?: (index: number) => void;
  selectedIndex?: number | null;
  onSelect?: (index: number) => void;
}

export function StaffTab({
  staff,
  teams,
  onAdd,
  onEdit,
  onDelete,
  onDuplicate,
  selectedIndex,
  onSelect,
}: StaffTabProps) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");

  const teamNames = useMemo(() => buildTeamNameMap(teams), [teams]);
  const repeated = useMemo(() => repeatedIds(staff), [staff]);
  const rows = useMemo(() => staff.map((s, i) => ({ s, i })), [staff]);
  const filtered = useMemo(() => {
    const q = foldForSearch(query.trim());
    if (!q) {
      return rows;
    }
    return rows.filter(({ s }) => {
      const name = foldForSearch(`${s.firstName} ${s.lastName}`);
      const clubName = s.club ? teamNames.get(s.club) : undefined;
      return (
        name.includes(q) ||
        foldForSearch(s.id).includes(q) ||
        foldForSearch(s.role).includes(q) ||
        foldForSearch(s.nationality).includes(q) ||
        foldForSearch(s.club).includes(q) ||
        foldForSearch(clubName ?? "").includes(q)
      );
    });
  }, [rows, query, teamNames]);
  function handleQueryChange(next: string) {
    setQuery(next);
  }

  return (
    <EntityListShell
      addLabel={t("worldEditor.addStaff")}
      onAdd={onAdd}
      emptyLabel={t("worldEditor.noStaff")}
      isEmpty={staff.length === 0}
      searchSlot={
        staff.length > 0 && (
          <div className="relative">
            <Search className="absolute left-2.5 top-1/2 -translate-y-1/2 w-3.5 h-3.5 text-gray-400 dark:text-gray-500 pointer-events-none" />
            <input
              type="text"
              value={query}
              onChange={(e) => handleQueryChange(e.target.value)}
              aria-label={t("worldEditor.searchStaff")}
              placeholder={t("worldEditor.searchStaff")}
              className="w-full pl-8 pr-3 py-1.5 text-xs rounded-lg border border-gray-200 dark:border-navy-600 bg-white dark:bg-navy-700 text-gray-900 dark:text-white placeholder-gray-400 dark:placeholder-gray-500 focus:outline-hidden focus:ring-2 focus:ring-primary-400 transition"
            />
          </div>
        )
      }
      footerSlot={<EntityListFooter matches={filtered.length} hasRecords={staff.length > 0} />}
    >
      <EntityRowList
        rows={filtered}
        itemKey={({ s: member }) => entityRowKey(member, repeated)}
        label={t("worldEditor.sectionStaff")}
        selectedIndex={selectedIndex}
        resetKey={query}
        onSelect={onSelect}
        renderRow={({ s: member, i }) => {
          const name = `${member.firstName} ${member.lastName}`.trim() || member.id;
          const roleColor = ROLE_COLOR[member.role] ?? "bg-gray-500";
          const roleAbbr = ROLE_ABBR[member.role] ?? member.role.slice(0, 2).toUpperCase();
          const clubName = member.club ? (teamNames.get(member.club) ?? member.club) : null;
          return (
            <EntityRow
              title={name}
              subtitle={[
                t(`worldEditor.staffRole.${member.role}`, { defaultValue: member.role }),
                clubName,
              ]
                .filter(Boolean)
                .join(" · ")}
              badge={
                <div
                  className={`flex items-center justify-center w-9 h-9 rounded-full text-white text-[10px] font-bold flex-shrink-0 ${roleColor}`}
                >
                  {roleAbbr}
                </div>
              }
              onEdit={() => onEdit(i)}
              onDelete={() => onDelete(i)}
              onDuplicate={onDuplicate ? () => onDuplicate(i) : undefined}
              duplicateLabel={t("worldEditor.duplicateEntity")}
              editLabel={t("worldEditor.editStaff")}
              deleteLabel={t("worldEditor.deleteStaff")}
              inVirtualList
              isSelected={selectedIndex === i}
              onClick={onSelect ? () => onSelect(i) : undefined}
            />
          );
        }}
      />
    </EntityListShell>
  );
}
