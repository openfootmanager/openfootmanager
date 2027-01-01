import { useEffect, useMemo, useState } from "react";

import { useCompetitionChoices } from "../../hooks/useCompetitionChoices";
import { clubCompetitionFromGame } from "../../lib/fixtures";
import type { GameStateData, LeagueData } from "../../store/gameStore";
import type { SeasonContextData, WorldCupChampionData } from "../../store/types";
import { nameTopScorers, type TopScorerEntry } from "./TournamentsTab.helpers";

interface UseTournamentsDataResult {
  teamNames: Record<string, string>;
  nationalTeamNames: Record<string, string>;
  nationalTeamNameKeys: Record<string, string>;
  userTeamId: string | null;
  seasonContext: SeasonContextData;
  isPreseason: boolean;
  shownCompetitions: LeagueData[];
  selectableCompetitions: LeagueData[];
  setSelectedCompetitionId: (id: string | null) => void;
  league: LeagueData | null;
  /** The league's leading scorers, or null until the slice says who they are. */
  topScorers: TopScorerEntry[] | null;
  /** The leagues with a final table, or undefined until the slice says which. */
  finalTableIds: string[] | undefined;
  currentSeason: number;
  worldCupChampion: WorldCupChampionData | null;
}

/**
 * Everything the tournaments screen reads: the competitions slice, the name
 * lookups it resolves, and which competition is on show.
 *
 * The slice is the source of truth, but it arrives asynchronously, so every
 * field but the scorers falls back to the equivalent on `gameState` while it loads. That keeps
 * the screen populated on first paint instead of flashing an empty table.
 */
export function useTournamentsData(gameState: GameStateData): UseTournamentsDataResult {
  const { competitionsView, userTeamId, followedIds, shownCompetitions, selectableCompetitions } =
    useCompetitionChoices(gameState);
  const [selectedCompetitionId, setSelectedCompetitionId] = useState<string | null>(null);

  // Fall back to name maps built from gameState while the slice loads. Each is
  // a separate binding, so its initializer runs on every render whether or not
  // the `??` below ends up using it — and it walks every team in the world
  // (~440). useMemo cuts that to one build per change of the underlying list.
  const fallbackTeamNames = useMemo<Record<string, string>>(
    () => Object.fromEntries((gameState.teams ?? []).map((t) => [t.id, t.name])),
    [gameState.teams],
  );
  const teamNames = competitionsView?.team_names ?? fallbackTeamNames;
  const fallbackNationalTeamNames = useMemo<Record<string, string>>(
    () => Object.fromEntries((gameState.national_teams ?? []).map((nt) => [nt.id, nt.name])),
    [gameState.national_teams],
  );
  const nationalTeamNames = competitionsView?.national_team_names ?? fallbackNationalTeamNames;
  const nationalTeamNameKeys = competitionsView?.national_team_name_keys ?? {};

  const seasonContext = gameState.season_context;
  const isPreseason = seasonContext.phase === "Preseason";

  const selected = selectableCompetitions.find((c) => c.id === selectedCompetitionId);
  const clubCompetitionId = competitionsView
    ? competitionsView.user_competition_id
    : clubCompetitionFromGame(gameState, shownCompetitions)?.id;
  const followedClubCompetition =
    clubCompetitionId && (followedIds.length === 0 || followedIds.includes(clubCompetitionId))
      ? shownCompetitions.find((c) => c.id === clubCompetitionId)
      : undefined;
  const finalTableIds = competitionsView?.final_table_competition_ids;
  // A new manager's club can have finished in a league the career never followed.
  const clubsFinalTable = selectableCompetitions.find(
    (c) => c.id === clubCompetitionId && finalTableIds?.includes(c.id),
  );
  const league =
    selected ??
    followedClubCompetition ??
    clubsFinalTable ??
    shownCompetitions.find((c) => userTeamId && c.participant_ids?.includes(userTeamId)) ??
    shownCompetitions[0] ??
    selectableCompetitions[0] ??
    gameState.league ??
    null;
  const topScorers =
    competitionsView && league
      ? nameTopScorers(competitionsView.top_scorers[league.id] ?? [], competitionsView.player_names)
      : null;
  const currentSeason = league?.season ?? 0;
  const isWorldCup = league?.kind === "InternationalNation";
  const worldCupChampions =
    competitionsView?.world_cup_champions ?? gameState.world_history?.world_cup_champions ?? [];
  const worldCupChampion = isWorldCup
    ? (worldCupChampions.find((c) => c.year === currentSeason) ?? null)
    : null;

  useEffect(() => {
    if (selectedCompetitionId !== null && !selected) setSelectedCompetitionId(null);
  }, [selectedCompetitionId, selected]);

  return {
    teamNames,
    nationalTeamNames,
    nationalTeamNameKeys,
    userTeamId,
    seasonContext,
    isPreseason,
    shownCompetitions,
    selectableCompetitions,
    setSelectedCompetitionId,
    league,
    topScorers,
    finalTableIds,
    currentSeason,
    worldCupChampion,
  };
}
