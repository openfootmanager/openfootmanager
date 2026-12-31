import type { ReactNode } from "react";
import { localizeCompetitionName } from "../../lib/competitionName";
import { formatWinRate } from "../../lib/winRate";
import { FREE_AGENT_TEAM_KEY, storedTeamLabel } from "../../lib/team";
import { Briefcase, Star, Trophy } from "lucide-react";
import { useTranslation } from "react-i18next";

import type {
  GameStateData,
  NewsArticle,
  SeasonAwardEntryData,
  SeasonAwardsData,
  SeasonManagerAwardEntryData,
} from "../../store/gameStore";
import { Badge, Card, CardBody } from "../ui";
import { PANEL_FOCUS_RING } from "../ui/focusRing";

interface AwardsCeremonyScreenProps {
  season: number;
  leagueName: string;
  competitionId?: string | null;
  gameState: GameStateData;
  awards?: SeasonAwardsData;
  article?: NewsArticle;
  onBack?: () => void;
  onContinue?: () => void;
  onSelectPlayer?: (id: string) => void;
  onSelectTeam?: (id: string) => void;
}

interface ResolvedPlayerWinner {
  entry: SeasonAwardEntryData | null;
  playerName: string;
  teamName: string;
  value: string;
  playerId: string | null;
  teamId: string | null;
}

interface ResolvedManagerWinner {
  entry: SeasonManagerAwardEntryData | null;
  managerName: string;
  teamName: string;
  winRate: string;
  teamId: string | null;
}

export default function AwardsCeremonyScreen({
  season,
  leagueName,
  competitionId,
  gameState,
  awards,
  article,
  onBack,
  onContinue,
  onSelectPlayer,
  onSelectTeam,
}: AwardsCeremonyScreenProps) {
  const { t } = useTranslation();
  // News already resolved the finished edition's name. Even the same id can have a new name today.
  const league = article
    ? leagueName
    : localizeCompetitionName(leagueName, gameState.competitions, t, competitionId);
  const goldenBoot = resolvePlayerWinner(
    awards?.golden_boot[0] ?? null,
    article,
    gameState,
    "goldenBoot",
    t,
  );
  const playerOfYear = resolvePlayerWinner(
    awards?.player_of_year[0] ?? null,
    article,
    gameState,
    "poty",
    t,
  );
  const hasGoldenBoot = awards
    ? awards.golden_boot.length > 0
    : goldenBoot.playerName !== "-" && goldenBoot.playerName !== "";
  const hasPlayerOfYear = awards
    ? awards.player_of_year.length > 0
    : playerOfYear.playerName !== "-" && playerOfYear.playerName !== "";
  const managerOfSeason = resolveManagerWinner(
    awards?.manager_of_season[0] ?? null,
    article,
    gameState,
  );

  return (
    <div className="mx-auto max-w-5xl space-y-5 py-6">
      <Card accent="accent">
        <CardBody className="flex flex-col gap-4 md:flex-row md:items-center md:justify-between">
          <div>
            <p className="text-xs font-heading font-bold uppercase tracking-[0.25em] text-accent-500">
              {t("awardsCeremony.title")}
            </p>
            <h2 className="text-2xl font-heading font-bold uppercase tracking-wide text-gray-900 dark:text-gray-100">
              {league
                ? t("awardsCeremony.subtitle", { season, league })
                : t("common.season", { n: season })}
            </h2>
          </div>
          <div className="flex flex-wrap gap-2 text-xs">
            <Badge variant="accent" size="md">
              {t("awardsCeremony.managerOfSeason")}
            </Badge>
            {hasGoldenBoot && (
              <Badge variant="primary" size="md">
                {t("awardsCeremony.goldenBoot")}
              </Badge>
            )}
            {hasPlayerOfYear && (
              <Badge variant="neutral" size="md">
                {t("awardsCeremony.playerOfYear")}
              </Badge>
            )}
          </div>
        </CardBody>
      </Card>

      <div className="grid grid-cols-1 gap-5 xl:grid-cols-3">
        <WinnerCard
          icon={<Briefcase className="h-6 w-6" />}
          accent="accent"
          title={t("awardsCeremony.managerOfSeason")}
          name={managerOfSeason.managerName}
          teamName={managerOfSeason.teamName}
          valueLabel={t("awardsCeremony.winRate")}
          value={managerOfSeason.winRate}
          onSelectTeam={
            managerOfSeason.teamId && onSelectTeam
              ? () => onSelectTeam(managerOfSeason.teamId!)
              : undefined
          }
        />
        {hasGoldenBoot && (
          <WinnerCard
            icon={<Trophy className="h-6 w-6" />}
            accent="primary"
            title={t("awardsCeremony.goldenBoot")}
            name={goldenBoot.playerName}
            teamName={goldenBoot.teamName}
            valueLabel={t("awardsCeremony.goals")}
            value={goldenBoot.value}
            onSelectName={
              goldenBoot.playerId && onSelectPlayer
                ? () => onSelectPlayer(goldenBoot.playerId!)
                : undefined
            }
            onSelectTeam={
              goldenBoot.teamId && onSelectTeam ? () => onSelectTeam(goldenBoot.teamId!) : undefined
            }
          />
        )}
        {hasPlayerOfYear && (
          <WinnerCard
            icon={<Star className="h-6 w-6" />}
            accent="none"
            title={t("awardsCeremony.playerOfYear")}
            name={playerOfYear.playerName}
            teamName={playerOfYear.teamName}
            valueLabel={t("awardsCeremony.rating")}
            value={playerOfYear.value}
            onSelectName={
              playerOfYear.playerId && onSelectPlayer
                ? () => onSelectPlayer(playerOfYear.playerId!)
                : undefined
            }
            onSelectTeam={
              playerOfYear.teamId && onSelectTeam
                ? () => onSelectTeam(playerOfYear.teamId!)
                : undefined
            }
          />
        )}
      </div>

      {(onBack || onContinue) && (
        <div className="flex flex-wrap justify-end gap-3">
          {onBack ? (
            <button
              type="button"
              onClick={onBack}
              className="rounded-xl border border-gray-200 px-4 py-2 font-heading font-bold uppercase tracking-wider text-gray-600 transition-colors hover:border-gray-300 hover:text-gray-900 dark:border-navy-600 dark:text-gray-300 dark:hover:border-navy-500 dark:hover:text-white"
            >
              {t("awardsCeremony.back")}
            </button>
          ) : null}
          {onContinue ? (
            <button
              type="button"
              onClick={onContinue}
              className="rounded-xl bg-primary-700 px-4 py-2 font-heading font-bold uppercase tracking-wider text-on-brand transition-colors hover:bg-primary-800"
            >
              {t("awardsCeremony.continue")}
            </button>
          ) : null}
        </div>
      )}
    </div>
  );
}

function resolvePlayerWinner(
  entry: SeasonAwardEntryData | null,
  article: NewsArticle | undefined,
  gameState: GameStateData,
  prefix: "goldenBoot" | "poty",
  t: (key: string) => string,
): ResolvedPlayerWinner {
  if (entry) {
    return {
      entry,
      playerName: entry.player_name,
      teamName: storedTeamLabel(entry.team_name, t),
      value: prefix === "goldenBoot" ? entry.value.toFixed(0) : entry.value.toFixed(1),
      playerId: entry.player_id || null,
      teamId: entry.team_id || null,
    };
  }

  const params = article?.i18n_params ?? {};
  const playerName = params[`${prefix}Winner`] ?? "-";
  // An article has no entry to read the club from: its param is the name, the free-agent key, or
  // (an older article) the English literal. A missing param stays "-".
  const teamParam = params[`${prefix}Team`];
  const teamName = teamParam === undefined ? "-" : storedTeamLabel(teamParam, t);
  const playerId =
    gameState.players.find((player) => {
      return player.full_name === playerName || player.match_name === playerName;
    })?.id ?? null;
  // The param says "no club" (the key, the old literal or nothing), not the label it was worded
  // as: a real club can carry the same name as the label, and must not be linked to.
  const hasNoClub =
    teamParam !== undefined && storedTeamLabel(teamParam, (key) => key) === FREE_AGENT_TEAM_KEY;
  const teamId = hasNoClub
    ? null
    : (gameState.teams.find((team) => team.name === teamName)?.id ?? null);
  const value =
    prefix === "goldenBoot" ? (params.goldenBootGoals ?? "-") : (params.potyRating ?? "-");

  return {
    entry: null,
    playerName,
    teamName,
    value,
    playerId,
    teamId,
  };
}

function resolveManagerWinner(
  entry: SeasonManagerAwardEntryData | null,
  article: NewsArticle | undefined,
  gameState: GameStateData,
): ResolvedManagerWinner {
  if (entry) {
    return {
      entry,
      managerName: entry.manager_name,
      teamName: entry.team_name,
      winRate: formatWinRate(entry.win_rate),
      teamId: entry.team_id || null,
    };
  }

  const params = article?.i18n_params ?? {};
  const teamName = params.managerTeam ?? "-";

  return {
    entry: null,
    managerName: params.managerWinner ?? "-",
    teamName,
    winRate: formatWinRate(params.managerWinRate),
    teamId: gameState.teams.find((team) => team.name === teamName)?.id ?? null,
  };
}

interface WinnerCardProps {
  icon: ReactNode;
  accent: "none" | "primary" | "accent";
  title: string;
  name: string;
  teamName: string;
  valueLabel: string;
  value: string;
  onSelectName?: () => void;
  onSelectTeam?: () => void;
}

function WinnerCard({
  icon,
  accent,
  title,
  name,
  teamName,
  valueLabel,
  value,
  onSelectName,
  onSelectTeam,
}: WinnerCardProps) {
  return (
    <Card accent={accent}>
      <CardBody className="space-y-4">
        <div className="flex items-start justify-between gap-4">
          <div>
            <p className="text-xs font-heading font-bold uppercase tracking-[0.2em] text-gray-400 dark:text-gray-500">
              {title}
            </p>
            {onSelectName ? (
              <button
                type="button"
                onClick={onSelectName}
                className={`mt-1 text-left text-2xl font-heading font-bold uppercase tracking-wide text-gray-900 transition-colors hover:text-selected dark:text-gray-100 rounded-sm ${PANEL_FOCUS_RING}`}
              >
                {name}
              </button>
            ) : (
              <p className="mt-1 text-2xl font-heading font-bold uppercase tracking-wide text-gray-900 dark:text-gray-100">
                {name}
              </p>
            )}
          </div>
          <div className="rounded-xl bg-gray-100 p-3 text-gray-700 dark:bg-navy-700 dark:text-gray-200">
            {icon}
          </div>
        </div>

        <div className="space-y-3">
          {onSelectTeam ? (
            <button
              type="button"
              onClick={onSelectTeam}
              className="text-left text-sm font-heading font-bold uppercase tracking-wider text-accent-500 transition-colors hover:text-accent-400"
            >
              {teamName}
            </button>
          ) : (
            <p className="text-sm font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400">
              {teamName}
            </p>
          )}
          <div className="rounded-lg bg-gray-50 p-3 dark:bg-navy-800/70">
            <p className="text-[11px] font-heading font-bold uppercase tracking-[0.18em] text-gray-400 dark:text-gray-500">
              {valueLabel}
            </p>
            <p className="mt-2 text-lg font-heading font-bold text-gray-800 dark:text-gray-100">
              {value}
            </p>
          </div>
        </div>
      </CardBody>
    </Card>
  );
}
