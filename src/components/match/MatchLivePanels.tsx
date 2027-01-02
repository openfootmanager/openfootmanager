import { choiceContrast } from "../ui/contrast";
import { useLayoutEffect, useRef, type RefObject, type UIEvent } from "react";
import { BarChart3, MessageSquare, Users } from "lucide-react";
import { useTranslation } from "react-i18next";

import { Button } from "../ui";
import { EventFeed, Lineups, MatchStats } from "./MatchPanels";
import type { MatchEvent, MatchSnapshot } from "./types";
import { INSET_FOCUS_RING } from "../ui/focusRing";

export type ActivePanel = "events" | "stats" | "lineups";

interface MatchLivePanelsProps {
  activePanel: ActivePanel;
  onSelectPanel: (panel: ActivePanel) => void;
  panelRef: RefObject<HTMLElement | null>;
  onScroll: (event: UIEvent<HTMLElement>) => void;
  snapshot: MatchSnapshot;
  importantEvents: MatchEvent[];
  playerJerseyMap: Map<string, number>;
  isFollowingCommentary: boolean;
  onBackToLive: () => void;
}

/** The tabbed match history and the action that returns to the latest play. */
export function MatchLivePanels({
  activePanel,
  onSelectPanel,
  panelRef,
  onScroll,
  snapshot,
  importantEvents,
  playerJerseyMap,
  isFollowingCommentary,
  onBackToLive,
}: MatchLivePanelsProps) {
  const { t } = useTranslation();
  const wasFollowing = useRef(isFollowingCommentary);

  // The resize observer can resume following and remove Back to live without a click. When that
  // happens while the action owns focus, keep focus in the history rather than dropping it to the
  // page.
  useLayoutEffect(() => {
    if (
      isFollowingCommentary &&
      !wasFollowing.current &&
      document.activeElement === document.body
    ) {
      panelRef.current?.focus({ preventScroll: true });
    }
    wasFollowing.current = isFollowingCommentary;
  }, [isFollowingCommentary, panelRef]);

  return (
    <div className="min-h-0 min-w-0 flex-1 flex flex-col relative">
      <div className="shrink-0 flex bg-white dark:bg-navy-800 border-b border-gray-200 dark:border-navy-700 transition-colors duration-300">
        {[
          {
            id: "events" as ActivePanel,
            label: t("match.events"),
            icon: <MessageSquare className="w-4 h-4" />,
          },
          {
            id: "stats" as ActivePanel,
            label: t("match.stats"),
            icon: <BarChart3 className="w-4 h-4" />,
          },
          {
            id: "lineups" as ActivePanel,
            label: t("match.lineups"),
            icon: <Users className="w-4 h-4" />,
          },
        ].map((tab) => (
          <button
            type="button"
            key={tab.id}
            aria-pressed={activePanel === tab.id}
            onClick={() => onSelectPanel(tab.id)}
            className={`${choiceContrast(activePanel === tab.id)} flex items-center gap-2 px-5 py-3 font-heading font-bold text-xs uppercase tracking-wider transition-colors border-b-2 ${
              activePanel === tab.id
                ? "text-selected border-primary-500 bg-primary-50 dark:bg-navy-700/50"
                : "text-gray-500 dark:text-gray-400 border-transparent hover:text-gray-700 dark:hover:text-gray-300"
            }`}
          >
            {tab.icon}
            {tab.label}
          </button>
        ))}
      </div>

      <section
        ref={panelRef}
        onScroll={onScroll}
        aria-label={t(`match.${activePanel}`)}
        // biome-ignore lint/a11y/noNoninteractiveTabindex: the scrollable history needs a tab stop for keyboard scrolling in WebKit
        tabIndex={0}
        className={`min-h-0 flex-1 overflow-auto overscroll-contain p-4 ${INSET_FOCUS_RING}`}
      >
        {activePanel === "events" && (
          <EventFeed
            events={importantEvents}
            snapshot={snapshot}
            playerJerseyMap={playerJerseyMap}
          />
        )}
        {activePanel === "stats" && <MatchStats snapshot={snapshot} />}
        {activePanel === "lineups" && <Lineups snapshot={snapshot} />}
      </section>

      {activePanel === "events" && !isFollowingCommentary ? (
        <div className="pointer-events-none absolute inset-x-0 bottom-4 z-10 flex justify-center">
          <Button size="sm" className="pointer-events-auto shadow-lg" onClick={onBackToLive}>
            {t("match.backToLive")}
          </Button>
        </div>
      ) : null}
    </div>
  );
}
