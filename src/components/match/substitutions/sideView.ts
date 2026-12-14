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
}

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
  };
}
