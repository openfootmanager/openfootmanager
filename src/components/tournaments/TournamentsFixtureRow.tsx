import FixtureRow from "../match/FixtureRow";
import type { TournamentsTeamLookup } from "./teamLookup";
import type { FixtureData } from "../../store/gameStore";

interface TournamentsFixtureRowProps {
  fixture: FixtureData;
  testId: string;
  teams: TournamentsTeamLookup;
}

export default function TournamentsFixtureRow({
  fixture,
  testId,
  teams,
}: TournamentsFixtureRowProps) {
  return (
    <FixtureRow
      fixtureId={fixture.id}
      homeId={fixture.home_team_id}
      awayId={fixture.away_team_id}
      homeName={teams.resolveTeamName(fixture.home_team_id)}
      awayName={teams.resolveTeamName(fixture.away_team_id)}
      result={fixture.status === "Completed" ? fixture.result : null}
      userTeamId={teams.userTeamId}
      isClubTeam={teams.isClubTeam}
      onSelectTeam={teams.onSelectTeam}
      movedFrom={fixture.postponement?.original_date}
      testId={testId}
    />
  );
}
