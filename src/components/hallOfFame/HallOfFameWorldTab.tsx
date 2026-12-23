import { Globe, Trophy, UserRound } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { ReactNode } from "react";

import type { GameStateData } from "../../store/gameStore";
import { countryName } from "../../lib/countries";
import { Badge, Card, CardBody, CardHeader, CountryFlag, TeamLogo } from "../ui";
import LegendsSection from "./LegendsSection";
import StatTile from "./StatTile";
import { useHallOfFameChampions } from "./useHallOfFameChampions";
import { useHallOfFameLegends } from "./useHallOfFameLegends";

interface HallOfFameWorldTabProps {
  gameState: GameStateData;
  onSelectPlayer?: (id: string) => void;
  onSelectTeam?: (id: string) => void;
}

export default function HallOfFameWorldTab({
  gameState,
  onSelectPlayer,
  onSelectTeam,
}: HallOfFameWorldTabProps) {
  const { t, i18n } = useTranslation();
  // A career switch can keep this tab mounted under an unchanged date.
  const careerToken = gameState.career_token ?? 0;
  const legends = useHallOfFameLegends(gameState.clock.current_date, careerToken);
  const titles = useHallOfFameChampions(gameState.clock.current_date, careerToken);
  // The backend names the titles; the screen only attaches the club it shows.
  const champions = titles.flatMap(({ season, team_id, record }) => {
    const team = gameState.teams.find((candidate) => candidate.id === team_id);
    return team ? [{ season, team, record }] : [];
  });
  const worldCupChampions = gameState.world_history?.world_cup_champions ?? [];

  return (
    <div className="space-y-5">
      <Card accent="primary">
        <CardBody className="flex flex-col gap-4 md:flex-row md:items-center md:justify-between">
          <div>
            <p className="text-xs font-heading font-bold uppercase tracking-[0.25em] text-primary-500">
              {t("hallOfFameWorld.title")}
            </p>
            <h2 className="text-2xl font-heading font-bold uppercase tracking-wide text-gray-900 dark:text-gray-100">
              {t("hallOfFameWorld.subtitle")}
            </h2>
          </div>
          <div className="grid grid-cols-2 gap-3 text-sm md:min-w-[20rem]">
            <SummaryTile
              icon={<UserRound className="h-4 w-4" />}
              label={t("hallOfFameWorld.legendsCount", { count: legends.length })}
              value={legends.length.toString()}
            />
            <SummaryTile
              icon={<Trophy className="h-4 w-4" />}
              label={t("hallOfFameWorld.championsCount", { count: champions.length })}
              value={champions.length.toString()}
            />
          </div>
        </CardBody>
      </Card>

      {worldCupChampions.length > 0 && (
        <section className="space-y-4">
          <div className="flex items-center justify-between gap-3">
            <h3 className="text-lg font-heading font-bold uppercase tracking-wide text-gray-900 dark:text-gray-100">
              {t("hallOfFameWorld.worldCupChampions")}
            </h3>
            <Badge variant="accent" size="md">
              {worldCupChampions.length}
            </Badge>
          </div>
          <div className="grid grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-3">
            {worldCupChampions.map((champion) => (
              <Card key={champion.year} accent="accent">
                <CardBody className="flex items-center justify-between gap-4">
                  <div data-testid={`world-cup-champion-${champion.year}`}>
                    <p className="text-xs font-heading font-bold uppercase tracking-[0.2em] text-gray-400 dark:text-gray-500">
                      {t("hallOfFameWorld.worldCupEdition", { year: champion.year })}
                    </p>
                    <p className="mt-1 text-xl font-heading font-bold uppercase tracking-wide text-accent-500">
                      {champion.nation_name}
                    </p>
                    {champion.nation_code ? (
                      <div className="mt-2 flex items-center gap-2 text-sm text-gray-500 dark:text-gray-400">
                        <CountryFlag
                          code={champion.nation_code}
                          locale={i18n.language}
                          className="text-sm leading-none"
                        />
                        <span>{countryName(champion.nation_code, i18n.language)}</span>
                      </div>
                    ) : null}
                  </div>
                  <div className="rounded-xl bg-accent-100 p-3 text-accent-600 dark:bg-accent-900/40 dark:text-accent-300">
                    <Globe className="h-6 w-6" />
                  </div>
                </CardBody>
              </Card>
            ))}
          </div>
        </section>
      )}

      <LegendsSection legends={legends} onSelectPlayer={onSelectPlayer} />

      <section className="space-y-4">
        <div className="flex items-center justify-between gap-3">
          <h3 className="text-lg font-heading font-bold uppercase tracking-wide text-gray-900 dark:text-gray-100">
            {t("hallOfFameWorld.pastChampions")}
          </h3>
          <Badge variant="accent" size="md">
            {champions.length}
          </Badge>
        </div>

        {champions.length === 0 ? (
          <Card>
            <CardBody className="py-10 text-center text-sm text-gray-500 dark:text-gray-400">
              {t("hallOfFameWorld.noChampions")}
            </CardBody>
          </Card>
        ) : (
          <div className="grid grid-cols-1 gap-4 xl:grid-cols-2">
            {champions.map((champion) => (
              <Card key={`${champion.team.id}-${champion.season}`} accent="accent">
                <CardBody className="flex flex-col gap-4 md:flex-row md:items-center md:justify-between">
                  <div>
                    <p className="text-xs font-heading font-bold uppercase tracking-[0.2em] text-gray-400 dark:text-gray-500">
                      {t("hallOfFameWorld.seasonLabel", { season: champion.season })}
                    </p>
                    <button
                      type="button"
                      onClick={() => onSelectTeam?.(champion.team.id)}
                      className="mt-1 text-left text-xl font-heading font-bold uppercase tracking-wide text-accent-500 transition-colors hover:text-accent-400"
                    >
                      {champion.team.name}
                    </button>
                    <div className="mt-2 flex items-center gap-2 text-sm text-gray-500 dark:text-gray-400">
                      <CountryFlag
                        code={champion.team.country}
                        locale={i18n.language}
                        className="text-sm leading-none"
                      />
                      <span>{countryName(champion.team.country, i18n.language)}</span>
                    </div>
                  </div>

                  <div className="flex items-center gap-4">
                    <TeamLogo
                      team={champion.team}
                      className="h-14 w-14 shrink-0 overflow-hidden rounded-xl bg-accent-100 dark:bg-accent-900/40 flex items-center justify-center text-sm font-heading font-bold text-accent-700 dark:text-accent-300"
                      imageClassName="h-11 w-11 object-contain drop-shadow"
                      fallback={<span>{champion.team.short_name.charAt(0)}</span>}
                    />
                    <div className="grid grid-cols-2 gap-3 text-sm md:min-w-[16rem]">
                      <StatTile
                        label={t("hallOfFameWorld.played")}
                        value={champion.record.played.toString()}
                      />
                      <StatTile
                        label={t("hallOfFameWorld.goals")}
                        value={champion.record.goals_for.toString()}
                      />
                      <StatTile
                        label={t("hallOfFameWorld.record")}
                        value={`${champion.record.won}-${champion.record.drawn}-${champion.record.lost}`}
                      />
                      <StatTile
                        label={t("hallOfFameWorld.goalDifference")}
                        value={(
                          champion.record.goals_for - champion.record.goals_against
                        ).toString()}
                      />
                    </div>
                  </div>
                </CardBody>
              </Card>
            ))}
          </div>
        )}
      </section>
    </div>
  );
}

interface SummaryTileProps {
  icon: ReactNode;
  label: string;
  value: string;
}

function SummaryTile({ icon, label, value }: SummaryTileProps) {
  return (
    <div className="rounded-xl bg-gray-50 p-3 dark:bg-navy-800/70">
      <div className="mb-2 flex items-center gap-2 text-gray-400 dark:text-gray-500">
        {icon}
        <span className="text-[11px] font-heading font-bold uppercase tracking-[0.18em]">
          {label}
        </span>
      </div>
      <p className="text-lg font-heading font-bold text-gray-800 dark:text-gray-100">{value}</p>
    </div>
  );
}
