import { useTranslation } from "react-i18next";

import type { PlayerAttribute } from "../../lib/playerAttributes";
import type { ListView } from "../../store/settingsStore";
import PlayerListFilters from "../players/PlayerListFilters";
import { Badge, Card, Select, ViewSwitch } from "../ui";
import { SquadColumnsButton } from "./SquadColumnsButton";
import {
  type FilterScope,
  isSquadQueryActive,
  SQUAD_FIT_STATUS_OPTIONS,
  type useSquadRosterFilters,
} from "./SquadRosterView.state";
import { squadPageQuery } from "./useSquadMatches";

interface SquadFilterBarProps {
  filters: ReturnType<typeof useSquadRosterFilters>;
  searchError: string | null;
  canGradeLineup: boolean;
  counts: {
    starterCount: number;
    benchCount: number;
    naturalFitCount: number;
    thinCoverageCount: number;
    outOfPositionCount: number;
    injuredCount: number;
  };
  shown: number;
  view: ListView;
  setView: (view: ListView) => void;
  attributeColumns: readonly PlayerAttribute[];
  chooseColumns: (chosen: PlayerAttribute[]) => void;
}

export function SquadFilterBar({
  filters,
  searchError,
  canGradeLineup,
  counts,
  shown,
  view,
  setView,
  attributeColumns,
  chooseColumns,
}: SquadFilterBarProps) {
  const { t } = useTranslation();
  const { query, statusFilter, patchQuery, setStatusFilter, clearFilters } = filters;
  const hasActiveFilters = isSquadQueryActive(query) || statusFilter !== "all";
  return (
    <Card>
      <div className="p-4 flex flex-wrap items-start gap-3">
        <div className="min-w-0 flex-1">
          <PlayerListFilters
            query={squadPageQuery(query)}
            onChange={patchQuery}
            statusOptions={[]}
            trailing={
              <>
                <Select
                  value={statusFilter}
                  onChange={(event) => setStatusFilter(event.target.value as FilterScope)}
                  aria-label={t("common.status")}
                >
                  <option value="all">{t("common.allPlayers")}</option>
                  <option value="xi">{t("preMatch.startingXI")}</option>
                  <option value="bench">{t("preMatch.substitutes")}</option>
                  {/* Keep a retained fit choice visible while grading is unavailable. */}
                  {SQUAD_FIT_STATUS_OPTIONS.filter(
                    ([value]) => canGradeLineup || value === statusFilter,
                  ).map(([value, label]) => (
                    <option key={value} value={value} disabled={!canGradeLineup}>
                      {t(label)}
                    </option>
                  ))}
                  <option value="injured">{t("common.injured")}</option>
                </Select>
                <button
                  type="button"
                  onClick={clearFilters}
                  disabled={!hasActiveFilters}
                  className={`px-3 py-2 rounded-lg text-xs font-heading font-bold uppercase tracking-wider transition-all focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-focus ${
                    hasActiveFilters
                      ? "bg-sunken text-fg-muted hover:bg-hover hover:text-fg"
                      : "bg-sunken text-fg-subtle cursor-not-allowed"
                  }`}
                >
                  {t("common.clear")}
                </button>
              </>
            }
          />
          {searchError ? (
            <p role="alert" className="text-caption text-danger">
              {searchError}
            </p>
          ) : null}
        </div>
        <div className="flex items-center gap-3">
          {view === "table" ? (
            <SquadColumnsButton chosen={attributeColumns} onChange={chooseColumns} />
          ) : null}
          <ViewSwitch value={view} onChange={setView} />
        </div>
      </div>
      <div className="px-4 pb-4 flex flex-wrap gap-2">
        <Badge variant="primary" size="sm">
          {counts.starterCount} {t("squad.starter")}
        </Badge>
        <Badge variant="neutral" size="sm">
          {counts.benchCount} {t("squad.benchOption")}
        </Badge>
        {canGradeLineup ? (
          <Badge variant="success" size="sm">
            {counts.naturalFitCount} {t("squad.naturalFit")}
          </Badge>
        ) : null}
        {/* Coverage counts natural starters by the backend's grade: nothing is claimed before it. */}
        {canGradeLineup ? (
          <Badge variant={counts.thinCoverageCount > 0 ? "accent" : "success"} size="sm">
            {counts.thinCoverageCount} {t("squad.needsCover")}
          </Badge>
        ) : null}
        {canGradeLineup ? (
          <Badge variant={counts.outOfPositionCount > 0 ? "danger" : "success"} size="sm">
            {counts.outOfPositionCount} {t("squad.outOfPosition")}
          </Badge>
        ) : null}
        <Badge variant={counts.injuredCount > 0 ? "danger" : "neutral"} size="sm">
          {counts.injuredCount} {t("common.injured")}
        </Badge>
        <Badge variant="primary" size="sm">
          {shown} {t("squad.playersLabel")}
        </Badge>
      </div>
      {canGradeLineup ? null : (
        <p role="status" className="px-4 pb-4 text-caption text-fg-muted">
          {t("common.lineupLoading")}
        </p>
      )}
    </Card>
  );
}
