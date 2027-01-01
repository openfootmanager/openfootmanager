import type { TFunction } from "i18next";

import type { GameStateData, LeagueData, TeamData, WorldRegionData } from "../store/gameStore";
import { buildRegionLabel } from "../lib/teamRegions";
import { domesticLeagueByClub, listedCountry } from "../components/teamSelection/clubCountry";

/**
 * The region each club is chosen in, by club id: the one a competition declares for the country the
 * club is listed under, else its league's own.
 *
 * A club in no league, from a country no competition declares a region for, is left out and cannot
 * be chosen.
 */
export function regionByClub(
  teams: readonly TeamData[],
  competitions: readonly LeagueData[],
): Map<string, string> {
  const leagueByClub = domesticLeagueByClub(competitions);
  const regionByCountry = new Map<string, string>();
  for (const { country_id, region_id } of competitions) {
    if (country_id && region_id && !regionByCountry.has(country_id)) {
      regionByCountry.set(country_id, region_id);
    }
  }

  const regions = new Map<string, string>();
  for (const team of teams) {
    const regionId =
      regionByCountry.get(listedCountry(team, leagueByClub)) ||
      leagueByClub.get(team.id)?.region_id ||
      regionByCountry.get(team.country);
    if (regionId) regions.set(team.id, regionId);
  }
  return regions;
}

/**
 * The regions a new career can be scoped to: each region clubs are chosen in (`regionByClub`), with
 * the countries it covers. The game itself carries no region list.
 */
export function regionsFromCompetitions(
  t: TFunction,
  gameState: GameStateData,
  competitions: LeagueData[],
): WorldRegionData[] {
  const byRegion = new Map<string, Set<string>>();
  const leagueByClub = domesticLeagueByClub(competitions);
  const clubRegions = regionByClub(gameState.teams, competitions);

  for (const team of gameState.teams) {
    const regionId = clubRegions.get(team.id);
    if (!regionId) {
      continue;
    }

    const existing = byRegion.get(regionId) ?? new Set<string>();
    existing.add(listedCountry(team, leagueByClub));
    byRegion.set(regionId, existing);
  }

  return Array.from(byRegion.entries())
    .map(([id, countryCodes]) => ({
      id,
      name: buildRegionLabel(t, id),
      country_codes: Array.from(countryCodes).sort(),
    }))
    .sort((left, right) => left.name.localeCompare(right.name));
}

export function sortCompetitions(competitions: LeagueData[]): LeagueData[] {
  return [...competitions].sort(
    (left, right) =>
      (left.priority ?? Number.MAX_SAFE_INTEGER) - (right.priority ?? Number.MAX_SAFE_INTEGER) ||
      left.name.localeCompare(right.name),
  );
}
