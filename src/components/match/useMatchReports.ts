import { useEffect, useState } from "react";

import { fetchMatchReport } from "../../services/scheduleService";
import type { CompactMatchReportData } from "../../store/types";

/** Where a match is found: the competition it belongs to and its own id. */
export interface MatchReference {
  competitionId: string;
  fixtureId: string;
}

/**
 * The reports of the matches a screen lists, by fixture id. They come together, so the list settles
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

    const readReport = async ({ competitionId, fixtureId }: MatchReference) => {
      try {
        return [fixtureId, await fetchMatchReport(competitionId, fixtureId)] as const;
      } catch (error) {
        console.warn("[useMatchReports] could not read a match's report", { fixtureId, error });
        return [fixtureId, null] as const;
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
