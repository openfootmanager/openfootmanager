import { useEffect, useState } from "react";

import { fetchMatchReport } from "../../services/scheduleService";
import type { CompactMatchReportData } from "../../store/types";

/** Where a match is found: the competition it belongs to and its own id. */
export interface MatchReference {
  competitionId: string;
  fixtureId: string;
}

/** A match as a key. A fixture's id is only unique within its competition, so both are in it. */
export function matchKey({ competitionId, fixtureId }: MatchReference): string {
  return JSON.stringify([competitionId, fixtureId]);
}

/**
 * The reports of the matches a screen lists, by `matchKey`. They come together, so the list settles
 * once. Until then, and for a match with no report or one that could not be read, there is no entry
 * or a null one, and the screen shows the match without its statistics.
 */
export function useMatchReports(
  matches: readonly MatchReference[],
): Record<string, CompactMatchReportData | null> {
  const [reports, setReports] = useState<Record<string, CompactMatchReportData | null>>({});
  // The list is built anew on every render; its text changes only when the matches do.
  const wanted = JSON.stringify(matches);

  useEffect(() => {
    const asked = JSON.parse(wanted) as MatchReference[];
    if (asked.length === 0) return;
    let isCancelled = false;

    const readReport = async (match: MatchReference) => {
      try {
        const report = await fetchMatchReport(match.competitionId, match.fixtureId);
        return [matchKey(match), report] as const;
      } catch (error) {
        console.warn("[useMatchReports] could not read a match's report", { ...match, error });
        return [matchKey(match), null] as const;
      }
    };

    void Promise.all(asked.map(readReport)).then((read) => {
      if (!isCancelled) setReports(Object.fromEntries(read));
    });

    return () => {
      isCancelled = true;
    };
  }, [wanted]);

  return reports;
}
