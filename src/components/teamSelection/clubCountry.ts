import type { LeagueData, TeamData } from "../../store/gameStore";

/**
 * The domestic league each club plays in, by club id. `competitions` come strongest first, and a club
 * in two (the halves of a split season) is given the first, so it is never listed twice.
 */
export function domesticLeagueByClub(competitions: readonly LeagueData[]): Map<string, LeagueData> {
  const leagueByClub = new Map<string, LeagueData>();
  for (const competition of competitions) {
    if (competition.kind !== "League" || competition.scope !== "Domestic") {
      continue;
    }
    const members = competition.participant_ids?.length
      ? competition.participant_ids
      : competition.standings.map((entry) => entry.team_id);
    for (const clubId of members) {
      if (!leagueByClub.has(clubId)) {
        leagueByClub.set(clubId, competition);
      }
    }
  }
  return leagueByClub;
}

/**
 * The country a club is chosen under: its league's, which need not be the club's own (a Welsh club in
 * the English league). A club in no league, or in a league of no country, is under its own.
 */
export function listedCountry(
  team: TeamData,
  leagueByClub: ReadonlyMap<string, LeagueData>,
): string {
  return leagueByClub.get(team.id)?.country_id || team.country;
}
