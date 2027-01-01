import { useState } from "react";
import MatchReportWindow from "../match/MatchReportWindow";
import { useFinalTable } from "../../hooks/useFinalTable";
import CompetitionsOverview from "./CompetitionsOverview";
import FinalTableNote from "./FinalTableNote";
import FinalTablePending from "./FinalTablePending";
import PreseasonCard from "./PreseasonCard";
import TournamentsAwardsGrid from "./TournamentsAwardsGrid";
import {
  buildTopScorers,
  isKnockoutCompetition,
  summarizeCompetitionProgress,
} from "./TournamentsTab.helpers";
import { useSeasonAwards } from "./useSeasonAwards";
import { useTournamentsData } from "./useTournamentsData";
import type { GameStateData } from "../../store/gameStore";
import TournamentsFixturesView from "./TournamentsFixturesView";
import TournamentsLeagueHeader from "./TournamentsLeagueHeader";
import TournamentsOverview from "./TournamentsOverview";
import TournamentsStandingsView from "./TournamentsStandingsView";
import TournamentsViewTabs, { type TournamentsView } from "./TournamentsViewTabs";
import type { TournamentsTeamLookup } from "./teamLookup";
import { nationalTeamDisplayName } from "../../lib/nationalTeams";
import { Trophy } from "lucide-react";
import { getCompetitiveFixtures } from "../../lib/helpers";
import { useTranslation } from "react-i18next";
import { isSeasonComplete } from "../../lib/seasonContext";
import { sortedStandings } from "../../lib/standings";

interface TournamentsTabProps {
  gameState: GameStateData;
  onSelectTeam: (id: string) => void;
  onSelectPlayer?: (id: string) => void;
}

export default function TournamentsTab({
  gameState,
  onSelectTeam,
  onSelectPlayer,
}: TournamentsTabProps) {
  const { t } = useTranslation();
  const {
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
  } = useTournamentsData(gameState);

  const [view, setView] = useState<TournamentsView>("overview");
  const { awards, awardsLoadState, retryAwards } = useSeasonAwards(
    currentSeason,
    view === "awards",
    gameState.clock?.current_date,
  );

  const { finalTable, pending } = useFinalTable(gameState, league, finalTableIds);

  if (!league) {
    return (
      <div className="max-w-4xl mx-auto text-center py-12">
        <Trophy className="w-12 h-12 text-gray-300 dark:text-navy-600 mx-auto mb-3" />
        <p className="text-gray-500 dark:text-gray-400 text-sm">{t("tournaments.noActive")}</p>
      </div>
    );
  }

  // The awards are this season's, whatever table is on show.
  const shown = (view !== "awards" && finalTable?.league) || league;
  const awaitsFirstTable = isPreseason && !finalTable;
  const standings = sortedStandings(shown.standings);

  const isKnockout = isKnockoutCompetition(shown);
  const knockoutRounds = shown.knockout_rounds ?? [];
  const groups = shown.groups ?? [];
  const participantCount = shown.participant_ids?.length ?? shown.standings.length;

  const competitiveFixtures = getCompetitiveFixtures(shown.fixtures);

  const progress = summarizeCompetitionProgress(competitiveFixtures);
  const { sortedMatchdays } = progress;
  // The backend decides when the season is over; counting played matchdays here asked only the
  // selected competition, which need not be the user's.
  const seasonComplete = isSeasonComplete(gameState);

  // Build fallback player name lookup from gameState.players while slice loads.
  const fallbackPlayerNames = Object.fromEntries(
    (gameState.players ?? []).map((p) => [
      p.id,
      {
        match_name: p.match_name,
        full_name: p.full_name,
        team_id: p.team_id ?? null,
        team_name: teamNames[p.team_id ?? ""] ?? null,
      },
    ]),
  );
  const resolvedPlayerNames =
    finalTable?.playerNames ??
    (Object.keys(playerNames).length > 0 ? playerNames : fallbackPlayerNames);

  const topScorers = buildTopScorers(competitiveFixtures, resolvedPlayerNames);

  const isClubTeam = (id: string) => id in teamNames;
  const resolveTeamName = (id: string) => {
    if (id in teamNames) return teamNames[id];
    return nationalTeamDisplayName(nationalTeamNameKeys[id], nationalTeamNames[id] ?? id, t);
  };

  const teams: TournamentsTeamLookup = {
    userTeamId,
    isClubTeam,
    resolveTeamName,
    onSelectTeam,
  };

  return (
    <div>
      {isPreseason && (
        <PreseasonCard
          seasonContext={seasonContext}
          hint={finalTable || pending ? null : t("season.tournamentsPreseasonHint")}
        />
      )}

      <TournamentsLeagueHeader
        league={shown}
        selectedCompetitionId={league.id}
        activeCompetitions={selectableCompetitions}
        onSelectCompetition={setSelectedCompetitionId}
        participantCount={participantCount}
        progress={progress}
        worldCupChampion={worldCupChampion}
      />

      {finalTable && view !== "awards" && (
        <FinalTableNote newSeasonStartsOn={finalTable.newSeasonStartsOn} />
      )}

      <TournamentsViewTabs view={view} onSelectView={setView} isKnockout={isKnockout} />

      {pending && view !== "awards" && <FinalTablePending answer={pending} />}

      {view === "overview" && !pending && (
        <TournamentsOverview
          standings={standings}
          groups={groups}
          knockoutRounds={knockoutRounds}
          isKnockout={isKnockout}
          isPreseason={awaitsFirstTable}
          topScorers={topScorers}
          teams={teams}
          onSelectPlayer={onSelectPlayer}
        />
      )}

      {view === "overview" && activeCompetitions.length > 1 && (
        <div className="mt-5">
          <CompetitionsOverview
            competitions={activeCompetitions}
            userTeamId={userTeamId}
            onSelect={setSelectedCompetitionId}
          />
        </div>
      )}

      <MatchReportWindow
        careerToken={gameState.career_token ?? 0}
        competitionId={shown.id}
        teams={gameState.teams}
        players={gameState.players}
      >
        {view === "standings" && !pending && (
          <TournamentsStandingsView
            league={shown}
            standings={standings}
            groups={groups}
            knockoutRounds={knockoutRounds}
            isKnockout={isKnockout}
            isPreseason={awaitsFirstTable}
            teams={teams}
          />
        )}
        {view === "fixtures" && !pending && (
          <TournamentsFixturesView sortedMatchdays={sortedMatchdays} teams={teams} />
        )}
      </MatchReportWindow>
      {/* Awards */}
      {view === "awards" && (
        <TournamentsAwardsGrid
          awards={awards}
          awardsLoadState={awardsLoadState}
          retryAwards={retryAwards}
          seasonComplete={seasonComplete}
          onSelectTeam={onSelectTeam}
          onSelectPlayer={onSelectPlayer}
        />
      )}
    </div>
  );
}
