import type { TeamData } from "../store/gameStore";

/** The translation key a season at no club is worded with, and the marker the backend carries it as. */
export const FREE_AGENT_TEAM_KEY = "common.freeAgent";

/** What older saves stored as the name of a season at no club: the English text itself. */
export const LEGACY_FREE_AGENT_TEAM_NAME = "Free Agent";

/**
 * A club's name by its id, ready to show: no id is the translated "free agent", and an id no club
 * has is the translated "unknown club". `t` is required so that no caller can leave it in English.
 */
export function getTeamName(
  teams: TeamData[],
  id: string | null,
  t: (key: string) => string,
): string {
  if (!id) return t(FREE_AGENT_TEAM_KEY);
  return teams.find((team) => team.id === id)?.name ?? t("common.unknownClub");
}

/**
 * A team name as stored on a career entry, an award or a news article, ready to show: a season at
 * no club stores no name (older saves stored the English literal), and is worded as the
 * translated "free agent". A club with a name keeps it whatever its id, because a package can
 * author a historical club by name alone.
 */
export function storedTeamLabel(
  teamName: string | null | undefined,
  t: (key: string) => string,
): string {
  const name = teamName?.trim() ?? "";
  const isNoClub =
    name === "" || name === LEGACY_FREE_AGENT_TEAM_NAME || name === FREE_AGENT_TEAM_KEY;
  return isNoClub ? t(FREE_AGENT_TEAM_KEY) : name;
}

export function getTeamShort(teams: TeamData[], id: string): string {
  return teams.find((team) => team.id === id)?.short_name ?? "???";
}
