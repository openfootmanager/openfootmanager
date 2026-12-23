import { Medal } from "lucide-react";
import { useTranslation } from "react-i18next";

import { countryName } from "../../lib/countries";
import type { HallOfFameLegendData } from "../../store/types";
import { translatePositionLabel } from "../squad/SquadTab.helpers";
import { Badge, Card, CardBody, CardHeader, CountryFlag } from "../ui";
import StatTile from "./StatTile";

/** One retired legend as a card. */
export default function LegendCard({
  legend,
  onSelectPlayer,
}: {
  legend: HallOfFameLegendData;
  onSelectPlayer?: (id: string) => void;
}) {
  const { t, i18n } = useTranslation();
  const footballNation = legend.football_nation || legend.nationality;

  return (
                <Card accent="primary">
                  <CardHeader
                    action={
                      <Badge variant="accent">{`${t("hallOfFameWorld.titles")}: ${legend.titles}`}</Badge>
                    }
                  >
                    <button
                      type="button"
                      onClick={() => onSelectPlayer?.(legend.player_id)}
                      className="text-left transition-colors hover:text-primary-500"
                    >
                      {legend.full_name}
                    </button>
                  </CardHeader>
                  <CardBody className="space-y-4">
                    <div className="flex items-start justify-between gap-4">
                      <div>
                        <div className="flex items-center gap-2 text-sm text-gray-500 dark:text-gray-400">
                          <CountryFlag
                            code={footballNation}
                            locale={i18n.language}
                            className="text-sm leading-none"
                          />
                          <span>{countryName(footballNation, i18n.language)}</span>
                        </div>
                        <p className="mt-2 text-xl font-heading font-bold uppercase tracking-wide text-gray-900 dark:text-gray-100">
                          {translatePositionLabel(t, legend.position)}
                        </p>
                        {legend.last_club_name ? (
                          <p className="mt-1 text-sm text-primary-500">
                            {`${t("hallOfFameWorld.lastClub")}: ${legend.last_club_name}`}
                          </p>
                        ) : null}
                      </div>
                      <div className="rounded-xl bg-primary-100 p-3 text-primary-700 dark:bg-primary-900/40 dark:text-primary-300">
                        <Medal className="h-6 w-6" />
                      </div>
                    </div>

                    <div className="grid grid-cols-2 gap-3 text-sm">
                      <StatTile
                        label={t("hallOfFameWorld.appearances")}
                        value={legend.appearances.toString()}
                      />
                      <StatTile
                        label={t("hallOfFameWorld.goals")}
                        value={legend.goals.toString()}
                      />
                      <StatTile
                        label={t("hallOfFameWorld.assists")}
                        value={legend.assists.toString()}
                      />
                      <StatTile
                        label={t("hallOfFameWorld.finalSeason")}
                        value={legend.final_season?.toString() ?? "-"}
                      />
                    </div>
                  </CardBody>
                </Card>
  );
}
