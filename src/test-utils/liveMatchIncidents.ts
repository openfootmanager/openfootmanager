import type { EnginePlayerData, MatchEvent, MatchSnapshot } from "../components/match/types";
import { emptyTeamStats } from "./teamStats";

/**
 * A live match in its 30th minute for the tests of what happens when the manager's side, Home FC,
 * loses a player: its eleven, its bench and the snapshot the match screen is drawn from.
 */

const player = (id: string, name: string, position: string) =>
  ({
    id,
    name,
    position,
    ovr: 60,
    condition: 80,
    role: "Standard",
    handling: 12,
    reflexes: 21,
    positioning: 43,
  }) as EnginePlayerData;

export const KEEPER = player("gk", "Keeper", "Goalkeeper");
const STOPPER = player("d1", "Stopper", "Defender");
export const SCHULZ = player("m1", "Schulz", "Midfielder");
export const NKOSI = player("f1", "Nkosi", "Forward");
export const ELEVEN = [
  KEEPER,
  STOPPER,
  ...["d2", "d3", "d4"].map((id) => player(id, `Back ${id}`, "Defender")),
  SCHULZ,
  ...["m2", "m3", "m4"].map((id) => player(id, `Mid ${id}`, "Midfielder")),
  NKOSI,
  player("f2", "Front f2", "Forward"),
];
export const RESERVE = player("b1", "Barbosa", "Goalkeeper");
export const SECOND_RESERVE = player("b2", "Maes", "Goalkeeper");
export const STEVENS = player("b3", "Stevens", "Midfielder");
const TAKERS = { free_kick_taker: null, corner_taker: null, penalty_taker: null, captain: null };

export const PLAYING: MatchSnapshot = {
  phase: "FirstHalf",
  current_minute: 30,
  home_score: 0,
  away_score: 0,
  possession: "Home",
  ball_zone: "Midfield",
  home_team: {
    id: "home",
    name: "Home FC",
    formation: "4-4-2",
    play_style: "Balanced",
    players: ELEVEN,
  },
  away_team: {
    id: "away",
    name: "Away FC",
    formation: "4-4-2",
    play_style: "Balanced",
    players: [],
  },
  home_bench: [RESERVE, STEVENS],
  away_bench: [],
  home_possession_pct: 50,
  away_possession_pct: 50,
  events: [],
  home_subs_made: 0,
  away_subs_made: 0,
  max_subs: 5,
  home_set_pieces: TAKERS,
  away_set_pieces: TAKERS,
  substitutions: [],
  allows_extra_time: false,
  home_stats: emptyTeamStats(),
  away_stats: emptyTeamStats(),
  home_yellows: {},
  away_yellows: {},
  sent_off: [],
  injured_off: [],
  home_needs_keeper: false,
  home_can_come_on: [RESERVE.id, STEVENS.id],
};

export const event = (event_type: string, player_id: string | null, minute = 31): MatchEvent => ({
  minute,
  event_type,
  side: "Home",
  zone: "Midfield",
  player_id,
  secondary_player_id: null,
});
