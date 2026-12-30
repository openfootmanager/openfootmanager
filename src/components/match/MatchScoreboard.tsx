import { Clock } from "lucide-react";
import { useTranslation } from "react-i18next";

import { TeamLogo } from "../ui";
import { phaseLabel } from "./helpers";
import type { MatchSnapshot } from "./types";

interface MatchTeam {
  name: string;
  short_name: string;
  colors?: { primary?: string; secondary?: string };
  media?: { logo?: string | null };
}

interface MatchScoreboardProps {
  snapshot: MatchSnapshot;
  homeTeam: MatchTeam;
  awayTeam: MatchTeam;
  homeTeamColor: string;
  awayTeamColor: string;
  isRunning: boolean;
}

/** The live band above the pitch: state, both clubs, the score and possession. */
export function MatchScoreboard({
  snapshot,
  homeTeam,
  awayTeam,
  homeTeamColor,
  awayTeamColor,
  isRunning,
}: MatchScoreboardProps) {
  const { t } = useTranslation();

  return (
    <>
      <div className="flex items-center justify-between gap-4">
        {/* Live indicator */}
        <div className="flex items-center gap-2">
          {isRunning && (
            <span className="relative flex h-2.5 w-2.5">
              <span className="motion-safe:animate-ping absolute inline-flex h-full w-full rounded-full bg-red-400 opacity-75" />
              <span className="relative inline-flex rounded-full h-2.5 w-2.5 bg-red-500" />
            </span>
          )}
          <span className="text-xs font-heading uppercase tracking-widest text-gray-500 dark:text-gray-400">
            {isRunning ? t("match.live") : t("match.paused")}
          </span>
        </div>

        {/* Scoreboard */}
        <div className="flex items-center gap-6">
          <div className="flex items-center gap-3">
            <div className="text-right">
              <p className="font-heading font-bold text-sm uppercase tracking-wider text-gray-800 dark:text-gray-200">
                {snapshot.home_team.name}
              </p>
              <p className="text-xs text-gray-500 dark:text-gray-400">
                {snapshot.home_team.formation}
              </p>
            </div>
            <TeamLogo
              team={homeTeam}
              className="w-10 h-10 rounded-lg flex items-center justify-center font-heading font-bold text-sm overflow-hidden"
              imageClassName="h-8 w-8 object-contain drop-shadow"
              style={{
                backgroundColor: `${homeTeamColor}30`,
                borderColor: homeTeamColor,
                borderWidth: 2,
              }}
            />
          </div>

          <div className="flex items-center gap-3">
            <span className="text-4xl font-heading font-bold text-gray-900 dark:text-white tabular-nums">
              {snapshot.home_score}
            </span>
            <div className="flex flex-col items-center">
              <span className="text-xs font-heading uppercase tracking-widest text-accent-700 dark:text-accent-400">
                {phaseLabel(snapshot.phase, t)}
              </span>
              <span className="text-2xl font-heading font-bold text-gray-500 dark:text-gray-400">
                {snapshot.current_minute}'
              </span>
            </div>
            <span className="text-4xl font-heading font-bold text-gray-900 dark:text-white tabular-nums">
              {snapshot.away_score}
            </span>
          </div>

          <div className="flex items-center gap-3">
            <TeamLogo
              team={awayTeam}
              className="w-10 h-10 rounded-lg flex items-center justify-center font-heading font-bold text-sm overflow-hidden"
              imageClassName="h-8 w-8 object-contain drop-shadow"
              style={{
                backgroundColor: `${awayTeamColor}30`,
                borderColor: awayTeamColor,
                borderWidth: 2,
              }}
            />
            <div className="text-left">
              <p className="font-heading font-bold text-sm uppercase tracking-wider text-gray-800 dark:text-gray-200">
                {snapshot.away_team.name}
              </p>
              <p className="text-xs text-gray-500 dark:text-gray-400">
                {snapshot.away_team.formation}
              </p>
            </div>
          </div>
        </div>

        <div className="flex items-center gap-2">
          <Clock className="w-4 h-4 text-gray-500 dark:text-gray-400" />
          <span className="text-sm font-heading text-gray-500 dark:text-gray-400 tabular-nums w-8">
            {snapshot.current_minute}'
          </span>
        </div>
      </div>

      {/* Possession bar */}
      <div className="mt-2">
        <div className="flex items-center gap-2 text-xs">
          <span className="font-heading font-bold text-primary-400 w-12 text-right">
            {snapshot.home_possession_pct.toFixed(0)}%
          </span>
          <div className="flex-1 h-1.5 bg-gray-300 dark:bg-navy-700 rounded-full overflow-hidden flex motion-safe:transition-colors motion-safe:duration-300">
            <div
              className="h-full bg-primary-500 motion-safe:transition-all motion-safe:duration-500"
              style={{ width: `${snapshot.home_possession_pct}%` }}
            />
            <div
              className="h-full bg-indigo-500 motion-safe:transition-all motion-safe:duration-500"
              style={{ width: `${snapshot.away_possession_pct}%` }}
            />
          </div>
          <span className="font-heading font-bold text-indigo-400 w-12">
            {snapshot.away_possession_pct.toFixed(0)}%
          </span>
        </div>
      </div>
    </>
  );
}
