import { useEffect, useMemo, useState } from "react";

import {
  clubCompetitionFromGame,
  competitionsOnShow,
  includingPlayedCompetitions,
} from "../../lib/fixtures";
import type { GameStateData, LeagueData } from "../../store/gameStore";
import type { SeasonContextData, WorldCupChampionData } from "../../store/types";
import {
  fetchCompetitionsView,
  type CompetitionsView,
  type PlayerNameEntry,
} from "../../services/competitionsService";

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
  const careerToken = gameState.career_token ?? 0;
  const [read, setRead] = useState<{ token: number; view: CompetitionsView } | null>(null);
  const competitionsView = read?.token === careerToken ? read.view : null;
  const [selectedCompetitionId, setSelectedCompetitionId] = useState<string | null>(null);

  const currentDate = gameState.clock?.current_date;
  // An agent can take a job for the player while this page is open, on the same day.
  const managedClubId = gameState.manager.team_id;

  useEffect(() => {
    let cancelled = false;
    fetchCompetitionsView()
      .then((view) => {
        if (!cancelled) setRead({ token: careerToken, view });
      })
      // A failed slice fetch is not fatal: every field below falls back to
      // gameState, so the screen still renders from the world already in
      // memory. The answer from before goes, since it may be for another club.
      // Worth surfacing once the screen has somewhere to show it.
      .catch(() => {
        if (!cancelled) setRead(null);
      });
    return () => {
      cancelled = true;
    };
  }, [currentDate, managedClubId, careerToken]);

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

  const userTeamId = competitionsView
    ? competitionsView.manager_team_id
    : gameState.manager.team_id;
  const seasonContext = gameState.season_context;
  const isPreseason = seasonContext.phase === "Preseason";

  // The competitions on show come from the slice; fall back to gameState while loading.
  const gsLeague = gameState.league ? [gameState.league] : [];
  const allCompetitions = competitionsView?.competitions ?? gameState.competitions ?? gsLeague;
  const activeIds =
    competitionsView?.active_competition_ids ?? gameState.active_competition_ids ?? [];
  const activeCompetitions = competitionsOnShow(allCompetitions, activeIds, userTeamId ?? null);

  const selectableCompetitions = includingPlayedCompetitions(
    activeCompetitions,
    allCompetitions,
    competitionsView?.final_table_competition_ids,
  );
  const selected = selectableCompetitions.find((c) => c.id === selectedCompetitionId);
  const clubCompetitionId = competitionsView
    ? competitionsView.user_competition_id
    : clubCompetitionFromGame(gameState, activeCompetitions)?.id;
  const followedClubCompetition =
    clubCompetitionId && (activeIds.length === 0 || activeIds.includes(clubCompetitionId))
      ? activeCompetitions.find((c) => c.id === clubCompetitionId)
      : undefined;
  const league =
    selected ??
    followedClubCompetition ??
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
    currentSeason,
    worldCupChampion,
  };
}
