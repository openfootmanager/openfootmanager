// The Hall of Fame's retired legends: search by name or nationality, narrow by position group, and
// read them as a table or as cards. Who is a legend, and their ranking, is the backend's.
import { Search } from "lucide-react";
import { useTranslation } from "react-i18next";

import { useListView } from "../../hooks/useListView";
import type { HallOfFameLegendData } from "../../store/types";
import PlayersPagination from "../players/PlayersPagination";
import { Badge, Card, CardBody, Select, SortControl, ViewSwitch } from "../ui";
import LegendCard from "./LegendCard";
import LegendsTable from "./LegendsTable";
import {
  LEGENDS_PER_PAGE,
  type LegendSortKey,
  startsAscending,
  useLegendList,
} from "./useLegendList";

/** The fields the cards sort by, named as the table's columns are. */
const SORT_OPTIONS: readonly { key: LegendSortKey; labelKey: string }[] = [
  { key: "ranking", labelKey: "hallOfFameWorld.ranking" },
  { key: "name", labelKey: "common.name" },
  { key: "titles", labelKey: "hallOfFameWorld.titles" },
  { key: "appearances", labelKey: "hallOfFameWorld.appearances" },
  { key: "goals", labelKey: "hallOfFameWorld.goals" },
  { key: "assists", labelKey: "hallOfFameWorld.assists" },
  { key: "finalSeason", labelKey: "hallOfFameWorld.finalSeason" },
];

export default function LegendsSection({
  legends,
  onSelectPlayer,
}: {
  legends: HallOfFameLegendData[];
  onSelectPlayer?: (id: string) => void;
}) {
  const { t, i18n } = useTranslation();
  const [view, setView] = useListView();
  const list = useLegendList(legends, i18n.language);

  return (
    <section className="space-y-4">
      <div className="flex items-center justify-between gap-3">
        <h3 className="text-heading font-heading font-bold uppercase tracking-label text-fg">
          {t("hallOfFameWorld.legends")}
        </h3>
        <div className="flex items-center gap-3">
          <Badge variant="primary" size="md">
            {legends.length}
          </Badge>
          {legends.length > 0 ? <ViewSwitch value={view} onChange={setView} /> : null}
        </div>
      </div>

      {legends.length === 0 ? (
        <Card>
          <CardBody className="py-10 text-center text-body text-fg-muted">
            {t("hallOfFameWorld.noLegends")}
          </CardBody>
        </Card>
      ) : (
        <>
          <div className="flex flex-wrap items-center gap-3">
            <div className="relative flex-1 min-w-[200px] max-w-sm">
              <Search
                aria-hidden="true"
                className="w-4 h-4 absolute left-3 top-1/2 -translate-y-1/2 text-fg-subtle"
              />
              <input
                type="text"
                aria-label={t("players.searchPlaceholder")}
                placeholder={t("players.searchPlaceholder")}
                value={list.search}
                onChange={(event) => list.changeSearch(event.target.value)}
                className="w-full pl-9 pr-3 py-2 rounded-lg bg-sunken border border-line text-body text-fg placeholder:text-fg-subtle focus:outline-hidden focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:ring-offset-page"
              />
            </div>
            <Select
              aria-label={t("common.position")}
              value={list.group}
              onChange={(event) => list.changeGroup(event.target.value)}
              selectSize="sm"
            >
              <option value="">{t("transfers.allPositions")}</option>
              {list.groups.map((group) => (
                <option key={group} value={group}>
                  {t(`common.positionGroups.${group}`, { defaultValue: group })}
                </option>
              ))}
            </Select>
          </div>

          {/* Always mounted, so a screen reader hears how many are left as the filters change. */}
          <p
            role="status"
            className={list.total === 0 ? "py-8 text-center text-body text-fg-muted" : "sr-only"}
          >
            {list.total === 0
              ? t("players.noMatch")
              : t("players.showingRange", {
                  from: (list.page - 1) * LEGENDS_PER_PAGE + 1,
                  to: Math.min(list.page * LEGENDS_PER_PAGE, list.total),
                  total: list.total,
                })}
          </p>

          {list.total === 0 ? null : view === "cards" ? (
            <>
              <div className="flex justify-end">
                <SortControl
                  options={SORT_OPTIONS.map(({ key, labelKey }) => ({ key, label: t(labelKey) }))}
                  sortKey={list.sort.key}
                  ascending={list.sort.direction === "asc"}
                  defaultAscending={startsAscending}
                  onChange={list.chooseSort}
                />
              </div>
              <div className="grid grid-cols-1 gap-5 xl:grid-cols-2">
                {list.rows.map((legend) => (
                  <LegendCard
                    key={legend.player_id}
                    legend={legend}
                    onSelectPlayer={onSelectPlayer}
                  />
                ))}
              </div>
            </>
          ) : (
            <Card>
              <CardBody className="p-0">
                <LegendsTable
                  rows={list.rows}
                  sort={list.sort}
                  onSort={list.toggleSort}
                  onSelectPlayer={onSelectPlayer}
                />
              </CardBody>
            </Card>
          )}

          <PlayersPagination
            page={list.page}
            pageSize={LEGENDS_PER_PAGE}
            total={list.total}
            totalPages={list.totalPages}
            onPage={list.setPage}
          />
        </>
      )}
    </section>
  );
}
