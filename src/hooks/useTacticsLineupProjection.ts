import { useEffect, useMemo, useState } from "react";

import { getTacticsLineup } from "../services/squadService";
import type { GamePlayerData, GameStateData, TeamData } from "../store/gameStore";
import type { TacticsLineup } from "../store/generated/TacticsLineup";
import { createSharedLoader } from "./sharedLoader";

export interface TacticsLineupAnswer {
  /** False until the backend has answered for the club as it stands now. */
  loaded: boolean;
  /**
   * The side the match would field, or null until it is loaded. Null once loaded only for a reply
   * that is not a lineup (a screen test's stand-in), which names no side.
   */
  lineup: TacticsLineup | null;
  /**
   * True while the request for the club as it stands now has failed and no answer has arrived (it
   * is asked again on its own). A screen that must not read a missing answer as "all is well" says
   * so instead of waiting in silence.
   */
  failed: boolean;
}

const loader = createSharedLoader<TacticsLineup | null>(
  // A reply that is not a lineup (a screen test's stand-in) names no side.
  async () => {
    const answer = await getTacticsLineup();
    return Array.isArray(answer?.eleven) ? answer : null;
  },
  "tactics lineup",
);

/** Forget what was loaded, so a test can start from the first request again. */
export function resetTacticsLineupCache(): void {
  loader.reset();
}

/**
 * What the side depends on: the career, the club, the day, its formation, its saved eleven and
 * roles, and each of its players' positions and availability. Any of these changing is a new
 * revision and so a new request. Empty when there is no club.
 */
export function tacticsLineupRevision(
  careerToken: number,
  team: TeamData | null,
  players: GamePlayerData[],
  clockDate: string,
): string {
  if (!team) return "";
  const squad = players
    .filter((player) => player.team_id === team.id)
    .map((player) => [
      player.id,
      player.injury?.days_remaining ?? 0,
      // Who is available is a function of these (an injury, a squad role) and of who else is there:
      // the backend's own flag is not read, so a screen holding the squad as `get_squad` answered it
      // and one holding the game's players ask for the same revision.
      player.squad_role ?? null,
      player.condition,
      // His positions decide where he fits, and so who the match picks and how he stands there.
      player.natural_position,
      player.alternate_positions ?? [],
    ]);
  // JSON, not a join: an id may hold any separator a join would use.
  return JSON.stringify([
    careerToken,
    team.id,
    clockDate,
    team.formation,
    // A slot the manager moved within its line changes who stands where, so it is a new revision.
    team.slot_positions ?? [],
    // A slot he stood somewhere on the pitch changes what the lineup says it does there.
    team.slot_spots ?? [],
    team.starting_xi_ids ?? [],
    team.player_roles ?? {},
    squad,
  ]);
}

/**
 * The backend's lineup for the manager's club (`get_tactics_lineup`): the eleven the match would
 * field, slot by slot, the bench and the rest. One request per revision, shared by every screen
 * that reads it and retried while one waits for it.
 */
export function useTacticsLineupProjection(revision: string): TacticsLineupAnswer {
  const [answer, setAnswer] = useState<{ revision: string; lineup: TacticsLineup | null } | null>(
    () => {
      const cached = loader.cached(revision);
      return cached === undefined ? null : { revision, lineup: cached };
    },
  );
  const [failedRevision, setFailedRevision] = useState<string | null>(null);

  useEffect(() => {
    if (revision === "") return undefined;
    return loader.subscribe(
      revision,
      (lineup) => setAnswer({ revision, lineup }),
      () => setFailedRevision(revision),
    );
  }, [revision]);

  // An answer for an earlier revision is not the club as it stands: not loaded until the new one lands.
  const current = answer?.revision === revision ? answer : null;
  return useMemo(
    () => ({
      loaded: current !== null,
      lineup: current?.lineup ?? null,
      failed: current === null && failedRevision === revision,
    }),
    [current, failedRevision, revision],
  );
}

/**
 * The backend's lineup for the manager's club, for any screen that needs where the club's slots are.
 * The revision is worked out from the one game every screen holds (never from a screen's own copy of
 * the squad, which a deferred `get_squad` leaves a day behind), so the dashboard, the squad, the
 * profile menu and Tactics share one loaded answer and one request per change, never one each.
 */
export function useClubLineup(gameState: GameStateData | null | undefined): TacticsLineupAnswer {
  const teamId = gameState?.manager?.team_id ?? null;
  const team = gameState?.teams?.find((candidate) => candidate.id === teamId) ?? null;
  return useTacticsLineupProjection(
    tacticsLineupRevision(
      gameState?.career_token ?? 0,
      team,
      gameState?.players ?? [],
      gameState?.clock?.current_date ?? "",
    ),
  );
}
