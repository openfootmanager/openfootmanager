import { useTranslation } from "react-i18next";

import StandingsTable from "./StandingsTable";
import TournamentsGroupTable from "./TournamentsGroupTable";
import TournamentsPreseasonNote from "./TournamentsPreseasonNote";
import TournamentsTopScorers from "./TournamentsTopScorers";
import { localizedRoundName, type TopScorerEntry } from "./TournamentsTab.helpers";
import type { TournamentsTeamLookup } from "./teamLookup";
import { Card, CardHeader, CardBody, Badge } from "../ui";
import type { LeagueData, StandingData } from "../../store/gameStore";

type Group = NonNullable<LeagueData["groups"]>[number];
type KnockoutRound = NonNullable<LeagueData["knockout_rounds"]>[number];

interface TournamentsOverviewProps {
  standings: StandingData[];
  groups: Group[];
  knockoutRounds: KnockoutRound[];
  isKnockout: boolean;
  isPreseason: boolean;
  /** Null until the backend says who they are: an empty list says nobody has scored. */
  topScorers: TopScorerEntry[] | null;
  teams: TournamentsTeamLookup;
  onSelectPlayer?: (id: string) => void;
}

/**
 * The competition at a glance: how it stands, and who is scoring.
 *
 * What "how it stands" means depends on the competition — a bracket's round
 * progress, a group stage's mini tables, or a league's own table — and during
 * preseason it means none of those, because nothing has been played yet.
 */
export default function TournamentsOverview({
  standings,
  groups,
  knockoutRounds,
  isKnockout,
  isPreseason,
  topScorers,
  teams,
  onSelectPlayer,
}: TournamentsOverviewProps) {
  const { t } = useTranslation();

  const groupGrid = (
    <div className="grid grid-cols-1 md:grid-cols-2">
      {groups.map((group) => (
        <TournamentsGroupTable key={group.id} group={group} teams={teams} />
      ))}
    </div>
  );

  const roundProgress = (
    <div className="divide-y divide-gray-100 dark:divide-navy-600">
      {knockoutRounds.map((round) => (
        <div
          key={round.id}
          className="flex items-center justify-between px-4 py-2.5"
          data-testid={`tournaments-round-summary-${round.id}`}
        >
          <span className="text-sm font-semibold text-gray-800 dark:text-gray-200">
            {localizedRoundName(t, round)}
          </span>
          <Badge variant={round.completed ? "accent" : "neutral"} size="sm">
            {round.completed ? t("tournaments.roundComplete") : t("tournaments.roundInProgress")}
          </Badge>
        </div>
      ))}
    </div>
  );

  // Same order as TournamentsStandingsView: what a competition has to show
  // depends on its shape, and a drawn bracket outranks the group stage feeding it.
  const summary = (() => {
    if (isKnockout) {
      if (groups.length > 0 && knockoutRounds.length === 0) return groupGrid;
      // Before the draw a cup has neither, and roundProgress over no rounds is
      // an empty panel. Say why it is empty, as the standings view does.
      if (knockoutRounds.length === 0) return <TournamentsPreseasonNote />;
      return roundProgress;
    }
    if (groups.length > 0) return groupGrid;
    if (isPreseason) return <TournamentsPreseasonNote />;
    return (
      <StandingsTable
        standings={standings}
        variant="compact"
        teams={teams}
        testIdPrefix="tournaments-overview-standing"
      />
    );
  })();

  return (
    <div className="grid grid-cols-1 lg:grid-cols-3 gap-5">
      <Card className="lg:col-span-2">
        <CardHeader>
          {isKnockout ? t("tournaments.bracket") : t("tournaments.leagueTable")}
        </CardHeader>
        <CardBody className="p-0">{summary}</CardBody>
      </Card>

      {topScorers && (
        <TournamentsTopScorers
          topScorers={topScorers}
          onSelectTeam={teams.onSelectTeam}
          onSelectPlayer={onSelectPlayer}
        />
      )}
    </div>
  );
}
