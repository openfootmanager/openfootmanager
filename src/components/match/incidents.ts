// Who the manager's side has lost and what can be done about it, read from the match as it stands.
// The engine says whether play may go on and who may come on; nothing here decides either.
import type { EnginePlayerData, IncidentKind, MatchIncident, MatchSnapshot } from "./types";

const EVENTS_OF: Record<IncidentKind, readonly string[]> = {
  SeriousInjury: ["Injury"],
  SentOff: ["RedCard", "SecondYellow"],
};

/** A player who has left the pitch and whom nobody has replaced. */
interface Departure {
  playerId: string;
  name: string;
  kind: IncidentKind;
  minute: number;
}

/** What the match waits for the manager to answer. */
export interface PendingIncident {
  departures: Departure[];
  /** Nobody is in goal, and the match does not go on until somebody is. */
  needsKeeper: boolean;
  /** Whoever goes in goal faces a penalty in the next minute. */
  facesAPenalty: boolean;
  /** The goalkeeper who left the goal empty, unless he has been replaced. */
  lostKeeperId: string | undefined;
  /** The player a substitution is most likely for: an injured one. */
  comingOffId: string | undefined;
  /** The goalkeepers on the bench who can come on now. */
  reserveKeepers: EnginePlayerData[];
  canSubstitute: boolean;
  substitutionsLeft: number;
  onThePitch: EnginePlayerData[];
}

/** Where in the match's events the player left the pitch; -1 when they do not say. */
function leavingIndex(snapshot: MatchSnapshot, playerId: string, kind: IncidentKind): number {
  return snapshot.events.reduce(
    (last, event, index) =>
      event.player_id === playerId && EVENTS_OF[kind].includes(event.event_type) ? index : last,
    -1,
  );
}

function departureOf(
  snapshot: MatchSnapshot,
  player: EnginePlayerData,
  kind: IncidentKind,
): Departure {
  return {
    playerId: player.id,
    name: player.name,
    kind,
    minute:
      snapshot.events[leavingIndex(snapshot, player.id, kind)]?.minute ?? snapshot.current_minute,
  };
}

/**
 * What `side`'s manager is asked now, or null when nothing holds the match. An empty goal is read
 * from the match itself, so it is asked about again after the screen was left; the `unanswered`
 * departures are the ones this screen has seen happen.
 */
export function pendingIncident(
  snapshot: MatchSnapshot,
  side: "Home" | "Away",
  unanswered: readonly MatchIncident[],
): PendingIncident | null {
  if (snapshot.phase === "Finished") return null;
  const home = side === "Home";
  const { players } = home ? snapshot.home_team : snapshot.away_team;
  const bench = home ? snapshot.home_bench : snapshot.away_bench;
  const needsKeeper = (home ? snapshot.home_needs_keeper : snapshot.away_needs_keeper) ?? false;
  const canComeOn = (home ? snapshot.home_can_come_on : snapshot.away_can_come_on) ?? [];

  const kindOf = (playerId: string): IncidentKind | undefined => {
    if (snapshot.sent_off.includes(playerId)) return "SentOff";
    return snapshot.injured_off.includes(playerId) ? "SeriousInjury" : undefined;
  };
  // A side can have lost one keeper after another: the one it waits for is the last to have gone. The
  // events are in the order they happened, so they tell two of the same minute apart too.
  const lostKeepers = players.flatMap(({ id, position }) => {
    const kind = position === "Goalkeeper" ? kindOf(id) : undefined;
    return kind ? [{ id, left: leavingIndex(snapshot, id, kind) }] : [];
  });
  const lostKeeperId = needsKeeper ? lostKeepers.sort((a, b) => b.left - a.left)[0]?.id : undefined;
  const asked = new Set(unanswered.map((incident) => incident.player_id));
  const departures = players.flatMap((player) => {
    const kind = kindOf(player.id);
    const isAsked = player.id === lostKeeperId || asked.has(player.id);
    return kind && isAsked ? [departureOf(snapshot, player, kind)] : [];
  });
  if (!needsKeeper && departures.length === 0) return null;

  const injured = departures.filter((departure) => departure.kind === "SeriousInjury");
  return {
    departures,
    needsKeeper,
    facesAPenalty: needsKeeper && snapshot.penalty_to_take === (home ? "Away" : "Home"),
    lostKeeperId,
    comingOffId: (injured.find((departure) => departure.playerId === lostKeeperId) ?? injured[0])
      ?.playerId,
    reserveKeepers: bench.filter(
      (player) => player.position === "Goalkeeper" && canComeOn.includes(player.id),
    ),
    canSubstitute: canComeOn.length > 0,
    substitutionsLeft: Math.max(
      0,
      snapshot.max_subs - (home ? snapshot.home_subs_made : snapshot.away_subs_made),
    ),
    onThePitch: players.filter((player) => kindOf(player.id) === undefined),
  };
}

/**
 * What is still to be asked once the engine has taken a change: a sending-off is answered by any
 * change, an injury only by replacing the player or by playing on, and a goalkeeper's by
 * whoever took his place in goal.
 */
export function unansweredAfterAChange(
  unanswered: readonly MatchIncident[],
  lostKeeperId: string | undefined,
): MatchIncident[] {
  return unanswered.filter(
    (incident) => incident.kind === "SeriousInjury" && incident.player_id !== lostKeeperId,
  );
}
