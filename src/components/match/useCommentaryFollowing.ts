import { useCallback, useEffect, useRef, useState, type UIEvent } from "react";

/** The bottom tolerance in px: scrollTop can be fractional while heights are rounded. */
const BOTTOM_TOLERANCE_PX = 1;

/**
 * Keeps the commentary panel following the latest play unless the reader scrolls away, and owns
 * the Back to live action that returns to it. Split from `MatchLive` so the component does not
 * carry another self-contained scrolling responsibility (#1274 review).
 */
export function useCommentaryFollowing(activePanel: string, eventCount: number) {
  const panelRef = useRef<HTMLElement>(null);
  const followingRef = useRef(true);
  const [isFollowing, setIsFollowing] = useState(true);

  useEffect(() => {
    followingRef.current = activePanel === "events";
    setIsFollowing(activePanel === "events");
    if (activePanel !== "events" && panelRef.current) {
      panelRef.current.scrollTop = 0;
    }
  }, [activePanel]);

  // Return to the latest play, resume following and put keyboard focus back on the history.
  const backToLive = useCallback(() => {
    followingRef.current = true;
    setIsFollowing(true);
    const panel = panelRef.current;
    if (panel) {
      panel.scrollTop = panel.scrollHeight;
      panel.focus({ preventScroll: true });
    }
  }, []);

  // A panel that grows, or a viewport that grows, can reach the bottom without a scroll event:
  // recheck whenever its box changes.
  useEffect(() => {
    if (activePanel !== "events") return;
    const panel = panelRef.current;
    if (!panel || typeof ResizeObserver === "undefined") return;
    const recheckBottom = () => {
      // Content growth can run this before the auto-follow effect, and the old scroll position
      // would then look like the reader left the bottom. Only notice a panel that now shows the
      // latest play; leaving the bottom stays the scroll handler's job.
      const atBottom =
        panel.scrollHeight - panel.clientHeight - panel.scrollTop <= BOTTOM_TOLERANCE_PX;
      if (atBottom && !followingRef.current) {
        followingRef.current = true;
        setIsFollowing(true);
      }
    };
    const observer = new ResizeObserver(recheckBottom);
    observer.observe(panel);
    if (panel.firstElementChild) observer.observe(panel.firstElementChild);
    return () => observer.disconnect();
  }, [activePanel]);

  // Only follow new plays while the reader is at the bottom of the history.
  useEffect(() => {
    if (panelRef.current && followingRef.current) {
      panelRef.current.scrollTop = panelRef.current.scrollHeight;
    }
  }, [eventCount, activePanel]);

  const onScroll = (event: UIEvent<HTMLElement>) => {
    if (activePanel !== "events") return;
    const panel = event.currentTarget;
    const following =
      panel.scrollHeight - panel.clientHeight - panel.scrollTop <= BOTTOM_TOLERANCE_PX;
    followingRef.current = following;
    setIsFollowing(following);
  };

  return { panelRef, isFollowing, backToLive, onScroll };
}
