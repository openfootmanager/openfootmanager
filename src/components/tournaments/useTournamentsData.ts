import { useEffect, useMemo, useState } from "react";

import { useCompetitionChoices } from "../../hooks/useCompetitionChoices";
import { clubCompetitionFromGame } from "../../lib/fixtures";
import type { GameStateData, LeagueData } from "../../store/gameStore";
import type { SeasonContextData, WorldCupChampionData } from "../../store/types";
import type { PlayerNameEntry } from "../../services/competitionsService";

interface UseTournamentsDataResult {
  teamNames: Record<string, string>;
  nationalTeamNames: Record<string, string>;
  nationalTeamNameKeys: Record<string, string>;
  playerNames: Record<string, PlayerNameEntry>;
  userTeamId: string | null;
  seasonContext: SeasonContextData;
  isPreseason: boolean;
  activeCompetitions: LeagueData[];
  selectableCompetitions: LeagueData[];
  setSelectedCompetitionId: (id: string | null) => void;
  league: LeagueData | null;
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
 * field falls back to the equivalent on `gameState` while it loads. That keeps
 * the screen populated on first paint instead of flashing an empty table.
 */
export function useTournamentsData(gameState: GameStateData): UseTournamentsDataResult {
  const { competitionsView, userTeamId, activeIds, activeCompetitions, selectableCompetitions } =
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

  // The player-name fallback stays in the component: it walks every player in
  // the world, and the component only needs it once a competition is on show.
  const playerNames = competitionsView?.player_names ?? {};

  const seasonContext = gameState.season_context;
  const isPreseason = seasonContext.phase === "Preseason";

  const selected = selectableCompetitions.find((c) => c.id === selectedCompetitionId);
  const clubCompetitionId = competitionsView
    ? competitionsView.user_competition_id
    : clubCompetitionFromGame(gameState, activeCompetitions)?.id;
  const followedClubCompetition =
    clubCompetitionId && (activeIds.length === 0 || activeIds.includes(clubCompetitionId))
      ? activeCompetitions.find((c) => c.id === clubCompetitionId)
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
    activeCompetitions.find((c) => userTeamId && c.participant_ids?.includes(userTeamId)) ??
    activeCompetitions[0] ??
    selectableCompetitions[0] ??
    gameState.league ??
    null;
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
    playerNames,
    userTeamId,
    seasonContext,
    isPreseason,
    activeCompetitions,
    selectableCompetitions,
    setSelectedCompetitionId,
    league,
    finalTableIds,
    currentSeason,
    worldCupChampion,
  };
}
