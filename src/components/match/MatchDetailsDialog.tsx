import { useTranslation } from "react-i18next";
import type { FixtureResult } from "../../services/scheduleService";
import type {
  CompactMatchEventData,
  CompactMatchReportData,
  GameStateData,
} from "../../store/types";
import { Button, Dialog } from "../ui";
import { getEventDisplay } from "./helpers";
import MatchEventSideBadge from "./MatchEventSideBadge";
import { QuickStat } from "./PostMatchHelpers";

export interface MatchScore {
  homeName: string;
  awayName: string;
  homeId: string;
  awayId: string;
  result: FixtureResult;
}

interface MatchDetailsProps {
  match: MatchScore;
  teams: GameStateData["teams"];
  players: GameStateData["players"];
  report: CompactMatchReportData;
  scorers?: string;
  onClose: () => void;
}

export function matchPlayerName(
  players: GameStateData["players"],
  id: string | null,
  unknown: string,
) {
  return id ? players.find((player) => player.id === id)?.match_name || id : unknown;
}

export default function MatchDetailsDialog({
  match,
  teams,
  players,
  report,
  scorers,
  onClose,
}: MatchDetailsProps) {
  const { t } = useTranslation();
  const { homeName, awayName, homeId, awayId, result } = match;
  const sideTeam = (id: string, name: string) => ({
    short_name: teams.find((team) => team.id === id)?.short_name || name.slice(0, 3).toUpperCase(),
  });
  const playerName = (id: string | null) => matchPlayerName(players, id, t("common.unknown"));

  const eventText = (event: CompactMatchEventData) => {
    const primary = playerName(event.player_id);
    const secondary = event.secondary_player_id;
    switch (event.event_type) {
      case "Goal":
        return secondary
          ? `${primary} (${t("match.assist", { name: playerName(secondary) })})`
          : primary;
      case "PenaltyGoal":
        return `${primary} (P)`;
      case "PenaltyMiss":
        return `${primary} (PM)`;
      case "Substitution":
        return `${primary} ${t("match.subFor", { name: playerName(secondary) })}`;
      default:
        return primary;
    }
  };

  const homeTeam = sideTeam(homeId, homeName);
  const awayTeam = sideTeam(awayId, awayName);
  const home = report.home_stats;
  const away = report.away_stats;
  const panel = "min-w-0 rounded-xl border border-line bg-sunken p-4";
  const heading = "mb-3 text-caption font-heading font-bold text-fg-muted";

  return (
    <Dialog
      label={t("match.matchDetails")}
      onClose={onClose}
      dismissOnBackdrop
      className="max-h-full w-full max-w-3xl overflow-y-auto rounded-2xl text-fg wrap-anywhere"
    >
      <div className="flex items-center justify-between gap-3 border-b border-line px-5 py-4">
        <div className="min-w-0">
          <p className="text-caption font-heading text-fg-muted">{t("match.matchDetails")}</p>
          <p className="text-heading font-heading font-bold tabular-nums">
            {homeName} {result.home_goals} – {result.away_goals} {awayName}
          </p>
        </div>
        <Button type="button" variant="ghost" className="shrink-0" onClick={onClose}>
          {t("common.close")}
        </Button>
      </div>
      <div className="grid gap-5 p-5 md:grid-cols-[1.15fr_0.85fr]">
        <div className={panel}>
          <h4 className={heading}>{t("match.matchEvents")}</h4>
          {report.events.length > 0 ? (
            <div className="flex flex-col gap-2">
              {report.events.map((event, index) => (
                <div
                  key={`${event.minute}-${event.event_type}-${index}`}
                  className="flex items-center gap-2 text-caption"
                >
                  <span className="w-8 shrink-0 text-right font-heading tabular-nums text-fg-muted">
                    {event.minute}'
                  </span>
                  <span>{getEventDisplay({ ...event, zone: "Midfield" }).icon}</span>
                  <span className="min-w-0 flex-1 font-medium">{eventText(event)}</span>
                  <MatchEventSideBadge side={event.side} homeTeam={homeTeam} awayTeam={awayTeam} />
                </div>
              ))}
            </div>
          ) : (
            <p className="text-caption text-fg-muted">{t("match.quietMatch")}</p>
          )}
        </div>
        <div className="flex min-w-0 flex-col gap-4">
          <div className={panel}>
            <h4 className={heading}>{t("match.quickStats")}</h4>
            <QuickStat
              label={t("match.possession")}
              home={`${home.possession_pct}%`}
              away={`${away.possession_pct}%`}
              homePct={home.possession_pct}
            />
            <QuickStat label={t("match.shots")} home={home.shots} away={away.shots} />
            <QuickStat
              label={t("match.shotsOnTarget")}
              home={home.shots_on_target}
              away={away.shots_on_target}
            />
            <QuickStat label={t("match.fouls")} home={home.fouls} away={away.fouls} />
            <QuickStat label={t("match.corners")} home={home.corners} away={away.corners} />
            <QuickStat
              label={t("match.yellowCards")}
              home={home.yellow_cards}
              away={away.yellow_cards}
            />
          </div>
          <div className={panel}>
            <h4 className={heading}>{t("match.scorers")}</h4>
            <p className="text-caption">{scorers || t("match.noGoals")}</p>
          </div>
        </div>
      </div>
    </Dialog>
  );
}
