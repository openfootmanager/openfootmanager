import type { TFunction } from "i18next";
import type { FixtureData, LeagueData } from "../../store/gameStore";
import type { KnockoutStage } from "../../store/generated/KnockoutStage";
import type { TopScorer } from "../../store/generated/TopScorer";
import type { PlayerNameEntry } from "../../services/competitionsService";

export function isKnockoutCompetition(competition: LeagueData): boolean {
  return (
    (competition.rules != null && competition.rules.format !== "LeagueTable") ||
    (competition.knockout_rounds?.length ?? 0) > 0
  );
}

/** A knockout round in the player's language, or its stored name when the backend gives no stage. */
export function localizedRoundName(
  t: TFunction,
  { name, stage }: { name: string; stage: KnockoutStage | null },
): string {
  if (!stage) return name;
  switch (stage.kind) {
    case "final":
      return t("tournaments.rounds.final");
    case "semifinal":
      return t("tournaments.rounds.semifinal");
    case "quarterfinal":
      return t("tournaments.rounds.quarterfinal");
    case "round_of":
      return t("tournaments.rounds.roundOf", { size: stage.size });
  }
}

export interface CompetitionProgress {
  /** Fixtures grouped by matchday, in playing order. */
  sortedMatchdays: Array<[number, FixtureData[]]>;
  completedMatchdays: number;
  totalMatchdays: number;
  /**
   * Awards only become final once the competition's season has fully played
   * out; before that the standings-based winners are just current leaders.
   */
  totalGoals: number;
  completedMatches: number;
}

export function summarizeCompetitionProgress(
  competitiveFixtures: FixtureData[],
): CompetitionProgress {
  const matchdays = new Map<number, FixtureData[]>();
  competitiveFixtures.forEach((fixture) => {
    const list = matchdays.get(fixture.matchday) || [];
    list.push(fixture);
    matchdays.set(fixture.matchday, list);
  });

  const sortedMatchdays = Array.from(matchdays.entries()).sort((a, b) => a[0] - b[0]);
  const completedMatchdays = sortedMatchdays.filter(([, fixtures]) =>
    fixtures.every((fixture) => fixture.status === "Completed"),
  ).length;
  const totalMatchdays = sortedMatchdays.length;

  return {
    sortedMatchdays,
    completedMatchdays,
    totalMatchdays,
    totalGoals: competitiveFixtures
      .filter((fixture) => fixture.result)
      .reduce((sum, fixture) => sum + (fixture.result!.home_goals + fixture.result!.away_goals), 0),
    completedMatches: competitiveFixtures.filter((fixture) => fixture.status === "Completed")
      .length,
  };
}

export interface TopScorerEntry {
  playerId: string;
  playerName: PlayerNameEntry;
  goals: number;
}

/**
 * The backend's leading scorers with the names to show, in the order it gives them. One with no entry
 * in `playerNames` is dropped rather than shown with a blank name.
 */
export function nameTopScorers(
  topScorers: TopScorer[],
  playerNames: Record<string, PlayerNameEntry>,
): TopScorerEntry[] {
  return topScorers.flatMap(({ player_id, goals }) => {
    const playerName = playerNames[player_id];
    return playerName ? [{ playerId: player_id, playerName, goals }] : [];
  });
}
