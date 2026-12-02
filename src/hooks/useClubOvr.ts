import { useEffect, useState } from "react";

import { fetchTeamCard } from "../services/teamsService";

interface Answer {
  teamId: string;
  revision: string;
  clubOvr: number | null;
}

/**
 * The club's Club OVR as the backend's teams card gives it: a number for the manager's own club and
 * his division rivals, null for any other club and for a club that cannot field eleven. It asks
 * again when `revision` moves (see `gameKnowledgeRevision`), and reads null until the answer for
 * this club and this revision lands, so a rating the club could see before a club change never
 * shows after it, nor after a failed request. No club id, no request.
 */
export function useClubOvr(teamId: string | null, revision: string): number | null {
  const [answer, setAnswer] = useState<Answer | null>(null);

  useEffect(() => {
    if (teamId === null) return;
    let cancelled = false;
    fetchTeamCard(teamId)
      .then((card) => {
        if (!cancelled) setAnswer({ teamId, revision, clubOvr: card?.club_ovr ?? null });
      })
      .catch((error: unknown) => {
        console.error("Failed to read the club's card:", error);
      });
    return () => {
      cancelled = true;
    };
  }, [teamId, revision]);

  return answer?.teamId === teamId && answer.revision === revision ? answer.clubOvr : null;
}
