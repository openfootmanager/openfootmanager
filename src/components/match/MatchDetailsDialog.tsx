import { useRef } from "react";
import { useTranslation } from "react-i18next";
import type { FixtureResult, NamedMatchReport } from "../../services/scheduleService";
import type {
  CompactMatchEventData,
  CompactMatchReportData,
  GameStateData,
} from "../../store/types";
import { Button, Dialog } from "../ui";
import { AbandonedMatchNotice } from "./AbandonedMatchNotice";
import { abandonmentOf, MATCH_ABANDONED } from "./abandonment";
import { getEventDisplay, getEventTypeLabel } from "./helpers";
import MatchEventSideBadge from "./MatchEventSideBadge";
import { QuickStat } from "./PostMatchHelpers";

export interface MatchScore {
  homeName: string;
  awayName: string;
  homeId: string;
  awayId: string;
  result: FixtureResult;
}

export interface MatchDetailsProps {
  match: MatchScore;
  teams: GameStateData["teams"];
  players: GameStateData["players"];
  report: NamedMatchReport | null | "loading" | "failed";
  onRetry?: () => void;
  scorers?: string;
  onClose: () => void;
}

/** Events whose visible text says what happened, so a screen reader needs no second label. */
const NAMED_IN_ITS_TEXT = new Set(["PenaltyGoal", "PenaltyMiss", MATCH_ABANDONED]);

export function matchPlayerName(
  players: GameStateData["players"],
  id: string | null,
  unknown: string,
  retiredNames?: NamedMatchReport["retired_player_names"],
) {
  if (!id) return unknown;
  const player = players.find((candidate) => candidate.id === id) ?? retiredNames?.[id];
  return player?.match_name?.trim() || player?.full_name?.trim() || unknown;
}

export default function MatchDetailsDialog({
  match,
  teams,
  players,
  report,
  scorers,
  onClose,
  onRetry,
}: MatchDetailsProps) {
  const { t } = useTranslation();
  const panelRef = useRef<HTMLDivElement>(null);
  const { homeName, awayName, result } = match;
  const retry = () => {
    // Retry disappears while the request runs, so move focus before removing it.
    panelRef.current?.focus();
    onRetry?.();
  };
  return (
    <Dialog
      panelRef={panelRef}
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
      {report === "failed" ? (
        <div className="flex flex-wrap items-center gap-4 p-5 text-body">
          <p role="alert" className="text-danger">
            {t("match.reportLoadFailed")}
          </p>
          <Button type="button" variant="outline" onClick={retry}>
            {t("common.retry")}
          </Button>
        </div>
      ) : report === "loading" || report === null ? (
        <p role="status" className="p-5 text-body text-fg-muted">
          {report === "loading" ? t("common.loading") : t("match.noReport")}
        </p>
      ) : (
        <ReportContent
          match={match}
          teams={teams}
          players={players}
          report={report.report}
          retiredNames={report.retired_player_names}
          scorers={scorers}
        />
      )}
    </Dialog>
  );
}

function ReportContent({
  match,
  teams,
  players,
  report,
  retiredNames,
  scorers,
}: Pick<MatchDetailsProps, "match" | "teams" | "players" | "scorers"> & {
  report: CompactMatchReportData;
  retiredNames: NamedMatchReport["retired_player_names"];
}) {
  const { t } = useTranslation();
  const { homeName, awayName, homeId, awayId } = match;
  const sideTeam = (id: string, name: string) => ({
    short_name: teams.find((team) => team.id === id)?.short_name || name.slice(0, 3).toUpperCase(),
  });
  const playerName = (id: string | null) =>
    matchPlayerName(players, id, t("common.unknown"), retiredNames);

  const eventText = (event: CompactMatchEventData) => {
    const primary = playerName(event.player_id);
    const secondary = event.secondary_player_id;
    switch (event.event_type) {
      case "Goal":
        return secondary
          ? `${primary} (${t("match.assist", { name: playerName(secondary) })})`
          : primary;
      case "PenaltyGoal":
      case "PenaltyMiss":
        return `${primary} (${getEventTypeLabel(event.event_type, t)})`;
      case "Substitution":
        return `${primary} ${t("match.subFor", { name: playerName(secondary) })}`;
      case MATCH_ABANDONED:
        return getEventTypeLabel(event.event_type, t);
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

  const abandonment = abandonmentOf(report.events);

  // Schedule rows carry only the score. The report keeps every goal, including penalties.
  const goals =
    scorers ??
    report.events
      .filter((event) => event.event_type === "Goal" || event.event_type === "PenaltyGoal")
      .map((event) => `${playerName(event.player_id)} ${event.minute}'`)
      .join(" • ");

  return (
    <div className="grid gap-5 p-5 md:grid-cols-[1.15fr_0.85fr]">
      {abandonment && (
        <div className="md:col-span-2">
          <AbandonedMatchNotice abandonment={abandonment} homeName={homeName} awayName={awayName} />
        </div>
      )}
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
                <span aria-hidden="true">
                  {getEventDisplay({ ...event, zone: "Midfield" }).icon}
                </span>
                {!NAMED_IN_ITS_TEXT.has(event.event_type) && (
                  <span className="sr-only">{getEventTypeLabel(event.event_type, t)}</span>
                )}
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
          <p className="text-caption">{goals || t("match.noGoals")}</p>
        </div>
      </div>
    </div>
  );
}
