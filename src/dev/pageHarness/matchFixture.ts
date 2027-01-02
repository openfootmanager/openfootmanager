import type {
  EnginePlayerData,
  MatchEvent,
  MatchIncident,
  MatchSnapshot,
  MinuteResult,
} from "../../store/liveMatchTypes";
import { slotPositionsOf } from "../../components/squad/SquadTab.helpers";
import { emptyTeamStats } from "../../test-utils/teamStats";
import * as fixture from "./fixture.generated";
import type { HarnessMatch } from "./harnessPage";
import { type CommandHandlers, UNANSWERED } from "./harnessIpc";

/** A player as the generated squad holds him, so his rating is a number and not one that may be missing. */
type SquadPlayer = (typeof fixture.squad)[number];

const TAKERS = { free_kick_taker: null, corner_taker: null, penalty_taker: null, captain: null };

function inTheMatch(player: SquadPlayer): EnginePlayerData {
  return {
    ...player.attributes,
    id: player.id,
    name: player.match_name,
    position: player.position,
    ovr: player.ovr,
    condition: player.condition,
    traits: [],
    role: "Standard",
  };
}

const groupOf = ({ position }: SquadPlayer): string | undefined =>
  fixture.positionGroups.find((entry) => entry.position === position)?.group;
const at = (group: string) =>
  fixture.squad.filter((player) => groupOf(player) === group).map(inTheMatch);
const KEEPERS = at("Goalkeeper");
const OUTFIELD = [
  ...at("Defender").slice(0, 4),
  ...at("Midfielder").slice(0, 4),
  ...at("Forward").slice(0, 2),
];
const ELEVEN = [...KEEPERS.slice(0, 1), ...OUTFIELD];
const FORMATION = "4-4-2";
const SLOT_POSITIONS = Object.fromEntries(
  slotPositionsOf(FORMATION).map((position, index) => [ELEVEN[index].id, position]),
);
const ON_THE_PITCH = new Set(ELEVEN.map((player) => player.id));
const OUTFIELD_BENCH = fixture.squad
  .filter((player) => groupOf(player) !== "Goalkeeper" && !ON_THE_PITCH.has(player.id))
  .slice(0, 6)
  .map(inTheMatch);

interface MatchCase {
  /** Who leaves: the goalkeeper, or the first of the midfielders. */
  lost: "keeper" | "midfielder";
  kind: MatchIncident["kind"];
  hasReserveKeeper: boolean;
  subsMade: number;
}

const CASES: Record<HarnessMatch, MatchCase> = {
  injured: { lost: "midfielder", kind: "SeriousInjury", hasReserveKeeper: true, subsMade: 1 },
  injuredNoSubs: { lost: "midfielder", kind: "SeriousInjury", hasReserveKeeper: true, subsMade: 5 },
  sentOff: { lost: "midfielder", kind: "SentOff", hasReserveKeeper: true, subsMade: 1 },
  keeperInjured: { lost: "keeper", kind: "SeriousInjury", hasReserveKeeper: true, subsMade: 1 },
  keeperSentOff: { lost: "keeper", kind: "SentOff", hasReserveKeeper: false, subsMade: 1 },
  goalkeeperPicker: { lost: "keeper", kind: "SentOff", hasReserveKeeper: true, subsMade: 5 },
};

const MAX_SUBS = 5;

/** The match a minute before the user's side loses the case's player. */
function beforeTheLoss({ hasReserveKeeper, subsMade }: MatchCase): MatchSnapshot {
  const reserves = hasReserveKeeper ? KEEPERS.slice(1, 2) : [];
  const bench = [...reserves, ...OUTFIELD_BENCH];
  const opponent = fixture.gameState.teams.find(
    (team) => team.id !== fixture.gameState.manager.team_id,
  );
  const club = fixture.gameState.teams.find(
    (team) => team.id === fixture.gameState.manager.team_id,
  );
  return {
    phase: "FirstHalf",
    current_minute: 30,
    home_score: 1,
    away_score: 0,
    possession: "Home",
    ball_zone: "Midfield",
    home_team: {
      id: club?.id ?? "",
      name: club?.name ?? "",
      formation: FORMATION,
      play_style: "Balanced",
      players: ELEVEN,
    },
    away_team: {
      id: opponent?.id ?? "",
      name: opponent?.name ?? "",
      formation: "4-4-2",
      play_style: "Balanced",
      players: [],
    },
    home_bench: bench,
    away_bench: [],
    home_possession_pct: 54,
    away_possession_pct: 46,
    events: [],
    home_subs_made: subsMade,
    away_subs_made: 0,
    max_subs: MAX_SUBS,
    home_set_pieces: TAKERS,
    away_set_pieces: TAKERS,
    substitutions: [],
    allows_extra_time: false,
    home_yellows: {},
    away_yellows: {},
    sent_off: [],
    injured_off: [],
    home_stats: emptyTeamStats(),
    away_stats: emptyTeamStats(),
    home_slot_positions: SLOT_POSITIONS,
    away_slot_positions: {},
    home_needs_keeper: false,
    away_needs_keeper: false,
    home_can_come_on: subsMade < MAX_SUBS ? bench.map((player) => player.id) : [],
    away_can_come_on: [],
  };
}

/**
 * A live match of the user's club that loses a player in its next minute, and the backend's answers
 * for it. The minute is played once; after it the match only counts on, and the one command it takes
 * is a player put in goal: this is for looking at the prompt, not for playing the match.
 */
export function matchFixture(match: HarnessMatch): {
  snapshot: MatchSnapshot;
  handlers: CommandHandlers;
} {
  const { lost, kind } = CASES[match];
  const before = beforeTheLoss(CASES[match]);
  const player = lost === "keeper" ? ELEVEN[0] : ELEVEN[5];
  const loss: MatchEvent = {
    minute: 31,
    event_type: kind === "SentOff" ? "RedCard" : "Injury",
    side: "Home",
    zone: "Midfield",
    player_id: player.id,
    secondary_player_id: null,
  };
  let now = before;

  function step(): MinuteResult[] {
    const isTheLoss = now === before;
    now = isTheLoss
      ? {
          ...before,
          current_minute: 31,
          events: [loss],
          sent_off: kind === "SentOff" ? [player.id] : [],
          injured_off: kind === "SeriousInjury" ? [player.id] : [],
          home_needs_keeper: lost === "keeper",
        }
      : { ...now, current_minute: now.current_minute + 1 };
    return [
      {
        minute: now.current_minute,
        phase: now.phase,
        events: isTheLoss ? [loss] : [],
        home_score: now.home_score,
        away_score: now.away_score,
        possession: now.possession,
        ball_zone: now.ball_zone,
        is_finished: false,
        incidents: isTheLoss ? [{ kind, player_id: player.id }] : [],
      },
    ];
  }

  return {
    snapshot: before,
    handlers: {
      step_live_match: step,
      get_match_snapshot: () => now,
      apply_match_command: ({ command }) => {
        if (!(command as { PutInGoal?: unknown }).PutInGoal) return UNANSWERED;
        now = { ...now, home_needs_keeper: false };
        return now;
      },
    },
  };
}
