import type { TFunction } from "i18next";

import type { GameStateData, LeagueData, WorldRegionData } from "../store/gameStore";
import { buildRegionLabel } from "../lib/teamRegions";
import { domesticLeagueByClub, listedCountry } from "../components/teamSelection/clubCountry";

/**
 * The regions a new career can be scoped to: each region a competition declares for a country clubs
 * are chosen under, with the countries it covers. The game itself carries no region list.
 *
 * A club in no league, from a country no competition declares a region for, is in none of them and
 * cannot be chosen.
 */
export function regionsFromCompetitions(
  t: TFunction,
  gameState: GameStateData,
  competitions: LeagueData[],
): WorldRegionData[] {
  const byRegion = new Map<string, Set<string>>();
  const leagueByClub = domesticLeagueByClub(competitions);
  const regionByCountry = new Map<string, string>();
  for (const { country_id, region_id } of competitions) {
    if (country_id && region_id && !regionByCountry.has(country_id)) {
      regionByCountry.set(country_id, region_id);
    }
  }

  for (const team of gameState.teams) {
    const country = listedCountry(team, leagueByClub);
    const regionId =
      regionByCountry.get(country) ||
      leagueByClub.get(team.id)?.region_id ||
      regionByCountry.get(team.country);
    if (!regionId) {
      continue;
    }

    const existing = byRegion.get(regionId) ?? new Set<string>();
    existing.add(country);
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
