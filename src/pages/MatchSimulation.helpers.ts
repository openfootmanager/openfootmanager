import type { MatchDayStage, MatchSnapshot } from "../components/match/types";

/**
 * The stage each engine phase is played or waited out on. The live screen has no stage of its own
 * for the whistle that ends normal time, the first period of extra time or the whistle that ends
 * extra time: it plays through them on the stage it was already on, so they map to that stage.
 */
const STAGE_FOR_PHASE: Record<string, MatchDayStage> = {
  PreKickOff: "prematch",
  FirstHalf: "first_half",
  HalfTime: "halftime",
  SecondHalf: "second_half",
  FullTime: "second_half",
  ExtraTimeFirstHalf: "second_half",
  ExtraTimeHalfTime: "extra_time_halftime",
  ExtraTimeSecondHalf: "extra_time_second_half",
  ExtraTimeEnd: "extra_time_second_half",
  PenaltyShootout: "penalty_shootout",
  Finished: "postmatch",
};

/**
 * The stage the match screen opens at for a match the backend already holds in `phase`: a match
 * rejoined from the dashboard is wherever it was left, not at its pre-match setup. A phase this
 * screen does not know opens at the pre-match stage, as every match did before the phase was read.
 */
export function stageForPhase(phase: string): MatchDayStage {
  return STAGE_FOR_PHASE[phase] ?? "prematch";
}

/** The two clubs of a match, as far as finding a club's side needs them. */
interface MatchClubs {
  home_team: Pick<MatchSnapshot["home_team"], "id">;
  away_team: Pick<MatchSnapshot["away_team"], "id">;
}

/**
 * The side of `match` the club `teamId` plays on, or none: a manager without a club, or a match
 * between two other clubs, has no side of it to manage.
 */
export function sideOfClub(
  match: MatchClubs,
  teamId: string | null | undefined,
): "Home" | "Away" | null {
  if (!teamId) return null;
  if (match.home_team.id === teamId) return "Home";
  if (match.away_team.id === teamId) return "Away";
  return null;
}
