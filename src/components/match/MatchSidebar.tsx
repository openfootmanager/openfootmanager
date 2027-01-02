import { choiceContrast } from "../ui/contrast";
import { Crosshair, Flag, RefreshCw, Shield, Target, Zap } from "lucide-react";
import type { RefObject } from "react";
import { useTranslation } from "react-i18next";

import MatchEventSideBadge from "./MatchEventSideBadge";
import { type MatchPace, MatchSpeedControl } from "./MatchSpeedControl";
import { ShapeFailure } from "./ShapeFailure";
import { MATCH_ABANDONED } from "./abandonment";
import { getEventDisplay, keyEventText } from "./helpers";
import { FORMATIONS, type MatchEvent, type MatchSnapshot } from "./types";
import { INSET_FOCUS_RING } from "../ui/focusRing";

interface MatchTeam {
  name: string;
  short_name: string;
  colors?: { primary?: string; secondary?: string };
  media?: { logo?: string | null };
}

interface MatchSidebarProps {
  snapshot: MatchSnapshot;
  userSide: "Home" | "Away" | null;
  isSpectator: boolean;
  importantEvents: MatchEvent[];
  homeTeam: MatchTeam;
  awayTeam: MatchTeam;
  pace: MatchPace;
  isRunning: boolean;
  transitioning: boolean;
  isFinished: boolean;
  /** A dialog over the match holds it: nothing here may play it on. */
  held: boolean;
  subsClosed: boolean;
  pauseRef: RefObject<HTMLButtonElement | null>;
  onTogglePause: () => void;
  onSelectPace: (pace: MatchPace) => void;
  onStep: () => void;
  onToggleSubPanel: () => void;
  onFormationChange: (formation: string) => void;
  onPlayStyleChange: (playStyle: string) => void;
  /** The engine's refusal of the last formation or play style change, if it refused. */
  shapeFailure: string | null;
}

/** The right-hand controls: speed, the manager's team changes and the key-events list. */
export function MatchSidebar({
  snapshot,
  userSide,
  isSpectator,
  importantEvents,
  homeTeam,
  awayTeam,
  pace,
  isRunning,
  transitioning,
  isFinished,
  held,
  subsClosed,
  pauseRef,
  onTogglePause,
  onSelectPace,
  onStep,
  onToggleSubPanel,
  onFormationChange,
  onPlayStyleChange,
  shapeFailure,
}: MatchSidebarProps) {
  const { t } = useTranslation();
  // While the match goes on without them; once it is over the reason is plain.
  const subsClosedEarly = subsClosed && !isFinished;
  const keyEvents = importantEvents
    .filter((e) =>
      [
        "Goal",
        "PenaltyGoal",
        "YellowCard",
        "RedCard",
        "SecondYellow",
        "Substitution",
        "PenaltyMiss",
        "Injury",
        MATCH_ABANDONED,
      ].includes(e.event_type),
    )
    .slice(-12)
    .reverse();

  return (
    <aside className="w-72 shrink-0 overflow-y-auto overscroll-contain bg-panel border-l border-line flex flex-col transition-colors duration-300">
      {/* Speed Controls */}
      <div className="shrink-0 p-4 border-b border-line">
        <MatchSpeedControl
          paused={!isRunning}
          pace={pace}
          onTogglePause={onTogglePause}
          onSelectPace={onSelectPace}
          onStep={onStep}
          // No Space while the screen hands over or a dialog is open over the match.
          enabled={!transitioning && !isFinished && !held}
          pauseRef={pauseRef}
        />
      </div>

      {/* User Controls */}
      {!isSpectator && userSide && (
        <div className="shrink-0 p-4 border-b border-gray-200 dark:border-navy-700 flex flex-col gap-2">
          <h3 className="text-caption font-heading font-bold uppercase tracking-widest text-gray-500 dark:text-gray-400 mb-1">
            {t("match.teamControls")}
          </h3>
          <button
            type="button"
            onClick={onToggleSubPanel}
            disabled={subsClosed}
            aria-describedby={subsClosedEarly ? "subs-closed-reason" : undefined}
            className="flex items-center gap-2 px-3 py-2 bg-gray-200 hover:bg-gray-300 dark:bg-navy-700 dark:hover:bg-navy-600 rounded-lg text-sm font-heading uppercase tracking-wider text-gray-700 dark:text-gray-300 transition-colors focus:outline-hidden focus-visible:ring-2 focus-visible:ring-focus disabled:cursor-not-allowed disabled:opacity-50"
          >
            <RefreshCw className="w-4 h-4" />
            {t("match.subs")} (
            {userSide === "Home" ? snapshot.home_subs_made : snapshot.away_subs_made}/
            {snapshot.max_subs})
          </button>
          {subsClosedEarly && (
            <p id="subs-closed-reason" className="text-caption text-fg-muted">
              {t("match.subsClosed")}
            </p>
          )}
          <div>
            <p className="text-caption font-heading uppercase tracking-widest text-gray-600 dark:text-gray-500 mb-1">
              {t("match.formation")}
            </p>
            <div className="flex flex-wrap gap-1">
              {FORMATIONS.map((f) => {
                const cur =
                  userSide === "Home" ? snapshot.home_team.formation : snapshot.away_team.formation;
                return (
                  <button
                    type="button"
                    key={f}
                    aria-pressed={cur === f}
                    onClick={() => onFormationChange(f)}
                    disabled={isFinished}
                    className={`${choiceContrast(cur === f)} px-2 py-1 rounded text-xs font-heading transition-colors focus:outline-hidden focus-visible:ring-2 focus-visible:ring-focus disabled:cursor-not-allowed disabled:opacity-50 ${cur === f ? "bg-primary-500/20 text-selected ring-1 ring-primary-500/50" : "bg-gray-100 text-gray-600 hover:text-gray-900 dark:bg-navy-700 dark:text-gray-400 dark:hover:text-gray-300"}`}
                  >
                    {f}
                  </button>
                );
              })}
            </div>
          </div>
          <div>
            <p className="text-[10px] font-heading uppercase tracking-widest text-gray-600 dark:text-gray-500 mb-1">
              {t("match.playStyle")}
            </p>
            <div className="flex flex-wrap gap-1">
              {[
                { id: "Balanced", icon: <Target className="w-3 h-3" /> },
                { id: "Attacking", icon: <Zap className="w-3 h-3" /> },
                { id: "Defensive", icon: <Shield className="w-3 h-3" /> },
                { id: "Possession", icon: <RefreshCw className="w-3 h-3" /> },
                { id: "Counter", icon: <Crosshair className="w-3 h-3" /> },
                { id: "HighPress", icon: <Flag className="w-3 h-3" /> },
              ].map((s) => {
                const cur =
                  userSide === "Home"
                    ? snapshot.home_team.play_style
                    : snapshot.away_team.play_style;
                return (
                  <button
                    type="button"
                    key={s.id}
                    aria-pressed={cur === s.id}
                    onClick={() => onPlayStyleChange(s.id)}
                    disabled={isFinished}
                    className={`${choiceContrast(cur === s.id)} flex items-center gap-1 px-2 py-1 rounded text-xs font-heading transition-colors focus:outline-hidden focus-visible:ring-2 focus-visible:ring-focus disabled:cursor-not-allowed disabled:opacity-50 ${cur === s.id ? "bg-primary-500/20 text-selected ring-1 ring-primary-500/50" : "bg-gray-100 text-gray-600 hover:text-gray-900 dark:bg-navy-700 dark:text-gray-400 dark:hover:text-gray-300"}`}
                  >
                    {s.icon}
                    {t(`common.playStyles.${s.id}`, s.id)}
                  </button>
                );
              })}
            </div>
          </div>
          <ShapeFailure failure={shapeFailure} />
        </div>
      )}

      {/* Keep the list usable when the controls force the sidebar to scroll. */}
      <div className="min-h-40 flex-1 flex flex-col p-4">
        <h3 className="shrink-0 text-xs font-heading font-bold uppercase tracking-widest text-gray-500 dark:text-gray-400 mb-3">
          {t("match.keyEvents")}
        </h3>
        <section
          aria-label={t("match.keyEvents")}
          // biome-ignore lint/a11y/noNoninteractiveTabindex: the scrollable key events need a tab stop for keyboard scrolling in WebKit
          tabIndex={0}
          className={`min-h-0 flex-1 overflow-auto overscroll-contain ${INSET_FOCUS_RING}`}
        >
          <div className="flex flex-col gap-1.5">
            {keyEvents.map((evt, i) => {
              const display = getEventDisplay(evt);
              return (
                <div key={i} className="flex items-center gap-2 text-xs">
                  <span className="text-gray-600 dark:text-gray-500 tabular-nums w-6 text-right font-heading">
                    {evt.minute}'
                  </span>
                  <span>{display.icon}</span>
                  <span className={`${display.color} font-medium truncate`}>
                    {keyEventText(snapshot, evt, t)}
                  </span>
                  <MatchEventSideBadge side={evt.side} homeTeam={homeTeam} awayTeam={awayTeam} />
                </div>
              );
            })}
            {keyEvents.length === 0 && (
              <p className="text-gray-600 dark:text-gray-500 text-xs">{t("match.noEventsYet")}</p>
            )}
          </div>
        </section>
      </div>
    </aside>
  );
}
