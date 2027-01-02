import { useTranslation } from "react-i18next";
import { useConditionBands } from "../../hooks/useConditionBands";
import { usePositionTable } from "../../hooks/usePositionGroups";
import type { MatchSnapshot, MatchEvent, EnginePlayerData } from "./types";
import { getEventDisplay, getEventTypeLabel, getPlayerName } from "./helpers";
import { getCommentary } from "./commentary";
import { Badge, TONE_TRACK, toneFillClass } from "../ui";
import { translatePositionAbbreviation } from "../squad/SquadTab.helpers";
import { homeShare } from "./statShare";

export function EventFeed({
  events,
  snapshot,
  playerJerseyMap,
}: {
  events: MatchEvent[];
  snapshot: MatchSnapshot;
  playerJerseyMap?: Map<string, number>;
}) {
  function displayName(playerId: string | null): string {
    const name = getPlayerName(snapshot, playerId);
    if (!name || !playerId || !playerJerseyMap) return name;
    const jersey = playerJerseyMap.get(playerId);
    return jersey != null ? `${name} (#${jersey})` : name;
  }
  const { t } = useTranslation();
  return (
    <div className="flex flex-col gap-1">
      {events.length === 0 ? (
        <div className="flex items-center justify-center h-40 text-gray-600 dark:text-gray-500">
          <p className="font-heading text-sm uppercase tracking-wider">
            {t("match.waitingKickoff")}
          </p>
        </div>
      ) : (
        events.map((evt, i) => {
          const display = getEventDisplay(evt);
          const isHome = evt.side === "Home";
          const commentary = getCommentary(evt, snapshot, t);
          return (
            <div
              key={i}
              className={`flex items-start gap-3 px-3 py-2 rounded-lg transition-colors ${display.important ? "bg-white dark:bg-navy-800/80 border border-gray-200 dark:border-navy-700 shadow-sm" : ""}`}
            >
              <span className="text-gray-600 dark:text-gray-500 tabular-nums font-heading text-sm w-8 text-right flex-shrink-0 pt-0.5">
                {evt.minute}'
              </span>
              <span className="text-lg flex-shrink-0">{display.icon}</span>
              <div className="flex-1 min-w-0">
                {commentary ? (
                  <>
                    <div className="flex items-center gap-2">
                      <span
                        className={`font-heading font-bold text-xs uppercase tracking-wider ${isHome ? "text-match-home" : "text-match-away"}`}
                      >
                        {commentary.headline}
                      </span>
                      <span className="text-xs text-gray-500 dark:text-gray-400">
                        {isHome ? snapshot.home_team.name : snapshot.away_team.name}
                      </span>
                    </div>
                    <p className="text-sm text-gray-700 dark:text-gray-300">{commentary.line}</p>
                    {evt.event_type === "Goal" && evt.secondary_player_id && (
                      <p className="text-xs text-gray-500 dark:text-gray-400">
                        {t("match.assist", {
                          name: displayName(evt.secondary_player_id),
                        })}
                      </p>
                    )}
                  </>
                ) : (
                  <>
                    <div className="flex items-center gap-2">
                      <span
                        className={`font-heading font-bold text-xs uppercase tracking-wider ${isHome ? "text-match-home" : "text-match-away"}`}
                      >
                        {isHome ? snapshot.home_team.name : snapshot.away_team.name}
                      </span>
                      <span className="text-xs text-gray-500 dark:text-gray-400">
                        {getEventTypeLabel(evt.event_type, t)}
                      </span>
                    </div>
                    {evt.player_id && (
                      <p className="text-sm text-gray-700 dark:text-gray-300 font-medium">
                        {displayName(evt.player_id)}
                        {evt.secondary_player_id && (
                          <span className="text-gray-500 dark:text-gray-400 font-normal">
                            {evt.event_type === "Goal"
                              ? ` (${t("match.assist", { name: displayName(evt.secondary_player_id) })})`
                              : evt.event_type === "Substitution"
                                ? ` ${t("match.subFor", { name: displayName(evt.secondary_player_id) })}`
                                : ""}
                          </span>
                        )}
                      </p>
                    )}
                  </>
                )}
              </div>
            </div>
          );
        })
      )}
    </div>
  );
}

export function MatchStats({ snapshot }: { snapshot: MatchSnapshot }) {
  const { t } = useTranslation();
  const { home_stats: home, away_stats: away } = snapshot;

  const stats = [
    {
      label: t("match.possession"),
      home: `${snapshot.home_possession_pct.toFixed(0)}%`,
      away: `${snapshot.away_possession_pct.toFixed(0)}%`,
      homePct: snapshot.home_possession_pct,
    },
    { label: t("match.shots"), home: home.shots, away: away.shots },
    { label: t("match.shotsOnTarget"), home: home.shots_on_target, away: away.shots_on_target },
    { label: t("match.fouls"), home: home.fouls, away: away.fouls },
    { label: t("match.corners"), home: home.corners, away: away.corners },
    { label: t("match.yellowCards"), home: home.yellow_cards, away: away.yellow_cards },
  ];

  return (
    <div className="max-w-lg mx-auto flex flex-col gap-3">
      {stats.map((stat, i) => {
        const pct = homeShare(stat.home, stat.away, stat.homePct);
        return (
          <div key={i}>
            <div className="flex justify-between text-xs mb-1">
              <span className="font-heading font-bold text-match-home tabular-nums">
                {stat.home}
              </span>
              <span className="text-gray-500 dark:text-gray-400 font-heading uppercase tracking-wider text-[10px]">
                {stat.label}
              </span>
              <span className="font-heading font-bold text-match-away tabular-nums">
                {stat.away}
              </span>
            </div>
            <div className="flex h-1.5 bg-gray-300 dark:bg-navy-700 rounded-full overflow-hidden transition-colors duration-300">
              {pct === null ? null : (
                <>
                  <div
                    className="h-full bg-primary-500 transition-all duration-500 motion-reduce:transition-none"
                    style={{ width: `${pct}%` }}
                  />
                  <div
                    className="h-full bg-indigo-500 transition-all duration-500 motion-reduce:transition-none"
                    style={{ width: `${100 - pct}%` }}
                  />
                </>
              )}
            </div>
          </div>
        );
      })}
    </div>
  );
}

export function Lineups({ snapshot }: { snapshot: MatchSnapshot }) {
  const { t } = useTranslation();
  const positionTable = usePositionTable();
  const conditionOf = useConditionBands();
  const renderTeam = (
    team: MatchSnapshot["home_team"],
    bench: EnginePlayerData[],
    side: "Home" | "Away",
    yellows: Record<string, number>,
    sentOff: string[],
  ) => {
    // The starters are grouped by the backend's lines; until its table arrives there are none, and
    // they show in the XI's own order instead, so the lineup is never empty.
    const groups = positionTable.loaded
      ? positionTable.lines().map((pos) => ({
          key: pos,
          label: t(`common.positionGroups.${pos}`, { defaultValue: pos }),
          players: team.players.filter((p) => p.position === pos),
        }))
      : [{ key: "all", label: null, players: team.players }];
    const subbedOnIds = new Set(
      snapshot.substitutions.filter((s) => s.side === side).map((s) => s.player_on_id),
    );
    const subbedOffIds = new Set(
      snapshot.substitutions.filter((s) => s.side === side).map((s) => s.player_off_id),
    );
    return (
      <div className="flex-1">
        <h4
          className={`font-heading font-bold text-sm uppercase tracking-wider mb-3 ${side === "Home" ? "text-match-home" : "text-match-away"}`}
        >
          {team.name}{" "}
          <span className="text-gray-600 dark:text-gray-500 font-normal text-xs">
            ({team.formation})
          </span>
        </h4>
        {groups.map(({ key, label, players }) => {
          if (players.length === 0) return null;
          return (
            <div key={key} className="mb-3">
              {label ? (
                <p className="text-[10px] font-heading uppercase tracking-widest text-gray-600 dark:text-gray-500 mb-1">
                  {label}
                </p>
              ) : null}
              {players.map((p) => {
                const isSentOff = sentOff.includes(p.id);
                const isInjuredOff = snapshot.injured_off.includes(p.id);
                const isOff = isSentOff || isInjuredOff;
                const yc = yellows[p.id] || 0;
                const isSubOn = subbedOnIds.has(p.id);
                return (
                  <div key={p.id} className="flex items-center gap-2 py-1 px-2 rounded text-xs">
                    {isSubOn && <span className="text-positive text-[10px]">▲</span>}
                    <span
                      className={`font-medium flex-1 truncate ${isOff ? "line-through text-fg-subtle" : "text-fg-muted"}`}
                    >
                      {p.name}
                    </span>
                    {yc > 0 && (
                      <span className="w-3 h-4 rounded-sm bg-yellow-400 text-navy-900 text-[8px] flex items-center justify-center font-bold">
                        {yc > 1 ? yc : ""}
                      </span>
                    )}
                    {isSentOff && <span className="w-3 h-4 rounded-sm bg-red-500" />}
                    {isInjuredOff && (
                      <Badge variant="danger" size="sm">
                        {t("match.eventTypes.Injury")}
                      </Badge>
                    )}
                    <div className="w-14 flex items-center gap-1">
                      <div className={`flex-1 h-1.5 ${TONE_TRACK} rounded-full overflow-hidden`}>
                        <div
                          data-testid={`lineup-condition-${p.id}`}
                          className={`h-full ${toneFillClass(conditionOf(p.condition)?.tone)} rounded-full transition-all`}
                          style={{ width: `${p.condition}%` }}
                        />
                      </div>
                      <span className="text-fg-muted tabular-nums text-caption w-6 text-right">
                        {Math.round(p.condition)}
                      </span>
                    </div>
                  </div>
                );
              })}
            </div>
          );
        })}

        {/* Bench */}
        {bench.length > 0 && (
          <div className="mt-3 pt-3 border-t border-gray-200 dark:border-navy-700">
            <p className="text-[10px] font-heading uppercase tracking-widest text-gray-600 dark:text-gray-500 mb-1">
              {t("match.bench")}
            </p>
            {bench.map((p) => {
              const wasSubbedOff = subbedOffIds.has(p.id);
              return (
                <div key={p.id} className="flex items-center gap-2 py-1 px-2 rounded text-xs">
                  {wasSubbedOff && <span className="text-danger text-[10px]">▼</span>}
                  <span className="text-gray-600 dark:text-gray-400 font-medium flex-1 truncate">
                    {p.name}
                  </span>
                  <Badge variant="neutral" size="sm">
                    {translatePositionAbbreviation(t, p.position)}
                  </Badge>
                  <span className="text-gray-500 dark:text-gray-400 tabular-nums text-[10px] w-6 text-right">
                    {Math.round(p.condition)}
                  </span>
                </div>
              );
            })}
          </div>
        )}

        {/* Sub History */}
        {snapshot.substitutions.filter((s) => s.side === side).length > 0 && (
          <div className="mt-3 pt-3 border-t border-gray-200 dark:border-navy-700">
            <p className="text-[10px] font-heading uppercase tracking-widest text-gray-600 dark:text-gray-500 mb-1">
              {t("match.substitutions")}
            </p>
            {snapshot.substitutions
              .filter((s) => s.side === side)
              .map((sub, i) => (
                <div key={i} className="flex items-center gap-1.5 py-0.5 text-[11px]">
                  <span className="text-gray-600 dark:text-gray-500 tabular-nums w-5 text-right font-heading">
                    {sub.minute}'
                  </span>
                  <span className="text-positive">▲</span>
                  <span className="text-gray-700 dark:text-gray-300 truncate">
                    {getPlayerName(snapshot, sub.player_on_id)}
                  </span>
                  <span className="text-danger">▼</span>
                  <span className="text-gray-500 dark:text-gray-400 truncate">
                    {getPlayerName(snapshot, sub.player_off_id)}
                  </span>
                </div>
              ))}
          </div>
        )}
      </div>
    );
  };
  return (
    <div className="flex gap-6">
      {renderTeam(
        snapshot.home_team,
        snapshot.home_bench,
        "Home",
        snapshot.home_yellows,
        snapshot.sent_off,
      )}
      <div className="w-px bg-gray-200 dark:bg-navy-700 transition-colors duration-300" />
      {renderTeam(
        snapshot.away_team,
        snapshot.away_bench,
        "Away",
        snapshot.away_yellows,
        snapshot.sent_off,
      )}
    </div>
  );
}
