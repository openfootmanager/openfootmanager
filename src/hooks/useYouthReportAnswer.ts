import { useEffect, useState } from "react";

/** One backend answer about a youth scouting report's prospects, by prospect id. */
type ByProspect<T> = Readonly<Record<string, T>>;

const NONE: ByProspect<never> = {};

/**
 * What `ask` answers about the prospects of one youth scouting report. `messageId` null asks nothing
 * (the open message is no youth report). It asks again when `revision` changes (see
 * `gameKnowledgeRevision`), and reads nothing until the answer for this report and this revision
 * arrives, so another report's answer never shows meanwhile or after a failed request. `ask` must be
 * the same function on every render.
 */
export function useYouthReportAnswer<T>(
  ask: (messageId: string) => Promise<ByProspect<T>>,
  messageId: string | null,
  revision: string,
): ByProspect<T> {
  const [answer, setAnswer] = useState<{
    messageId: string;
    revision: string;
    byProspect: ByProspect<T>;
  } | null>(null);

  useEffect(() => {
    if (messageId === null) return;
    let cancelled = false;
    ask(messageId)
      .then((byProspect) => {
        // An answer of nothing (a build without the command) reads as none, never a crash.
        if (!cancelled) setAnswer({ messageId, revision, byProspect: byProspect ?? NONE });
      })
      .catch((error: unknown) => {
        console.error("Failed to read about the prospects of a youth report:", error);
      });
    return () => {
      cancelled = true;
    };
  }, [ask, messageId, revision]);

  return answer !== null && answer.messageId === messageId && answer.revision === revision
    ? answer.byProspect
    : NONE;
}
