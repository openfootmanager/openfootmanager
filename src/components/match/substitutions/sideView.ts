import type { PlayerRole } from "../../../store/types";
import type { EnginePlayerData, MatchSnapshot } from "../types";
import { knockMinutes } from "./knocks";

/** What one side of the snapshot holds: its eleven, its bench and the figures about them. */
export interface SideView {
  team: MatchSnapshot["home_team"];
  bench: EnginePlayerData[];
  yellows: Record<string, number>;
  subsMade: number;
  /** The minute each of the side's players last took a knock. */
  knocks: Record<string, number>;
  /** The roles the slot each starter stands in admits, by player id, as the engine says them. */
  admittedRoles: Record<string, PlayerRole[]>;
  /** The position each starter plays, by player id, as the match has it. */
  slotPositions: Record<string, string>;
}

const NO_ROLES: Record<string, PlayerRole[]> = {};
const NO_POSITIONS: Record<string, string> = {};

export function sideView(snapshot: MatchSnapshot, side: "Home" | "Away"): SideView {
  const home = side === "Home";
  const team = home ? snapshot.home_team : snapshot.away_team;
  const bench = home ? snapshot.home_bench : snapshot.away_bench;
  const playerIds = new Set([...team.players, ...bench].map((player) => player.id));
  return {
    team,
    bench,
    yellows: home ? snapshot.home_yellows : snapshot.away_yellows,
    subsMade: home ? snapshot.home_subs_made : snapshot.away_subs_made,
    knocks: knockMinutes(snapshot.events, playerIds),
    admittedRoles: (home ? snapshot.home_admitted_roles : snapshot.away_admitted_roles) ?? NO_ROLES,
    slotPositions:
      (home ? snapshot.home_slot_positions : snapshot.away_slot_positions) ?? NO_POSITIONS,
  };
}
