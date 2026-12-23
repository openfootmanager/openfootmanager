import { useTranslation } from "react-i18next";

import { countryName } from "../../lib/countries";
import type { SortState } from "../../lib/sortRows";
import { translatePositionLabel } from "../squad/SquadTab.helpers";
import { CountryFlag, DataTable, type DataTableColumn } from "../ui";
import type { LegendSortKey, RankedLegend } from "./useLegendList";

export default function LegendsTable({
  rows,
  sort,
  onSort,
  onSelectPlayer,
}: {
  rows: RankedLegend[];
  sort: SortState<LegendSortKey>;
  onSort: (key: LegendSortKey) => void;
  onSelectPlayer?: (id: string) => void;
}) {
  const { t, i18n } = useTranslation();
  const figure = (
    key: LegendSortKey,
    header: string,
    value: (legend: RankedLegend) => number | null,
    drawer = false,
  ): DataTableColumn<RankedLegend> => ({
    key,
    header,
    cell: (legend) => value(legend) ?? "-",
    numeric: true,
    sortable: true,
    drawer,
  });
  const columns: DataTableColumn<RankedLegend>[] = [
    {
      key: "ranking",
      header: "#",
      headerLabel: t("hallOfFameWorld.ranking"),
      cell: (legend) => legend.rank,
      numeric: true,
      sortable: true,
    },
    {
      key: "name",
      header: t("common.player"),
      cell: (legend) => legend.full_name,
      primary: true,
      sortable: true,
    },
    {
      key: "position",
      header: t("common.position"),
      cell: (legend) => translatePositionLabel(t, legend.position),
    },
    {
      key: "nationality",
      header: t("common.nationality"),
      cell: (legend) => {
        const nation = legend.football_nation || legend.nationality;
        return (
          <span className="flex items-center gap-1.5">
            <CountryFlag code={nation} locale={i18n.language} decorative />
            {countryName(nation, i18n.language) ?? nation}
          </span>
        );
      },
      drawer: true,
    },
    {
      key: "lastClub",
      header: t("hallOfFameWorld.lastClub"),
      cell: (legend) => legend.last_club_name ?? "-",
      drawer: true,
      wrap: true,
    },
    figure("titles", t("hallOfFameWorld.titles"), (legend) => legend.titles),
    figure("appearances", t("hallOfFameWorld.appearances"), (legend) => legend.appearances),
    figure("goals", t("hallOfFameWorld.goals"), (legend) => legend.goals),
    figure("assists", t("hallOfFameWorld.assists"), (legend) => legend.assists, true),
    figure("finalSeason", t("hallOfFameWorld.finalSeason"), (legend) => legend.final_season, true),
  ];

  return (
    <DataTable
      label={t("hallOfFameWorld.legends")}
      columns={columns}
      rows={rows}
      rowKey={(legend) => legend.player_id}
      rowName={(legend) => legend.full_name}
      sort={sort}
      onSortChange={(key) => onSort(key as LegendSortKey)}
      onOpen={onSelectPlayer ? (legend) => onSelectPlayer(legend.player_id) : undefined}
    />
  );
}
