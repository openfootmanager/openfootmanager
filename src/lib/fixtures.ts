import type { TFunction } from "i18next";
import type { FixtureData, GameStateData, LeagueData } from "../store/gameStore";
import { competitionDisplayName } from "./competitionName";

/**
 * The one label rule for a fixture's competition slot ("Matchday 3", "Friendly",
 * "Copa Libertadores"). Exhaustive over the competition kind, so a new kind is a
 * compile error here instead of a fixture that silently calls itself a friendly.
 */
export function getFixtureDisplayLabel(
  t: TFunction,
  fixture: Pick<FixtureData, "competition" | "matchday">,
  competitionName?: string,
): string {
  const kind = fixture.competition;
  switch (kind) {
    case "League":
      return t("common.matchday", { n: fixture.matchday });
    case "PreseasonTournament":
      return t("season.preseasonTournament");
    case "Friendly":
      return t("season.friendly");
    case "Cup":
    case "ContinentalClub":
    case "InternationalClub":
    case "InternationalNation":
    case "FriendlyCup":
      return competitionName || t(`teamSelect.kinds.${kind}`);
    default: {
      const unhandled: never = kind;
      return unhandled;
    }
  }
}

/** The name of the competition a fixture belongs to, when the game knows it. */
export function getFixtureCompetitionName(
  gameState: Pick<GameStateData, "competitions">,
  fixture: Pick<FixtureData, "competition_id">,
  t: TFunction,
): string | undefined {
  if (!fixture.competition_id) {
    return undefined;
  }
  const competition = gameState.competitions?.find(
    (candidate) => candidate.id === fixture.competition_id,
  );
  return competition ? competitionDisplayName(competition, t) : undefined;
}

export function getCompetitiveFixtures(fixtures: FixtureData[]): FixtureData[] {
  return fixtures.filter((fixture) => fixture.competitive);
}

export function findNextFixture(fixtures: FixtureData[], teamId: string): FixtureData | undefined {
  return fixtures.reduce<FixtureData | undefined>((nextFixture, fixture) => {
    const involvesTeam = fixture.home_team_id === teamId || fixture.away_team_id === teamId;

    if (fixture.status !== "Scheduled" || !involvesTeam) {
      return nextFixture;
    }

    if (!nextFixture) {
      return fixture;
    }

    if (fixture.date !== nextFixture.date) {
      return fixture.date < nextFixture.date ? fixture : nextFixture;
    }

    if (fixture.matchday !== nextFixture.matchday) {
      return fixture.matchday < nextFixture.matchday ? fixture : nextFixture;
    }

    return fixture.id < nextFixture.id ? fixture : nextFixture;
  }, undefined);
}

/** Every competition of the world, or the one league of a save from before there was a list. */
export function getAllCompetitions(
  gameState: Pick<GameStateData, "competitions" | "league">,
): LeagueData[] {
  if (gameState.competitions && gameState.competitions.length > 0) {
    return gameState.competitions;
  }
  return gameState.league ? [gameState.league] : [];
}

/**
 * Names the season each competition is in and whether it has a result. It changes when a season ends
 * and when a new one's first match is played, and either can come without a new day: an agent can
 * end a season, or start a match, while a page is open.
 */
export function seasonsInPlayKey(
  gameState: Pick<GameStateData, "competitions" | "league">,
): string {
  return getAllCompetitions(gameState)
    .map(({ id, season, standings }) => {
      const hasResult = standings.some((row) => row.played > 0);
      return `${id} ${season} ${hasResult ? "started" : "waiting"}`;
    })
    .join("|");
}

/**
 * The competitions the career follows: whose matches make the news. Never ask it for the club's own
 * matches, which are the player's whether he follows their competition or not: that is
 * `getClubFixtures`.
 */
export function getActiveCompetitions(
  gameState: Pick<GameStateData, "competitions" | "league" | "active_competition_ids">,
): LeagueData[] {
  const competitions = getAllCompetitions(gameState);
  const activeIds = gameState.active_competition_ids ?? [];
  if (activeIds.length === 0) {
    return competitions;
  }

  return competitions.filter((competition) => activeIds.includes(competition.id));
}

/**
 * The matches of the manager's club, in every competition it plays in. A national team's match is
 * never the club's, even when a package gives the club the id of a national side.
 */
export function getClubFixtures(
  gameState: Pick<GameStateData, "competitions" | "league" | "manager">,
): FixtureData[] {
  const teamId = gameState.manager?.team_id ?? null;
  if (!teamId) {
    return [];
  }

  return getAllCompetitions(gameState)
    .filter((competition) => competition.kind !== "InternationalNation")
    .flatMap((competition) => competition.fixtures)
    .filter(
      (fixture) =>
        fixture.competition !== "InternationalNation" &&
        (fixture.home_team_id === teamId || fixture.away_team_id === teamId),
    );
}

/** National sides' tournaments hold no club, even one a package gave a national side's id. */
function competitionIncludesClub(competition: LeagueData, clubId: string): boolean {
  if (competition.kind === "InternationalNation") {
    return false;
  }
  return (
    (competition.participant_ids?.includes(clubId) ?? false) ||
    competition.standings.some((entry) => entry.team_id === clubId) ||
    competition.fixtures.some(
      (fixture) => fixture.home_team_id === clubId || fixture.away_team_id === clubId,
    )
  );
}

/** Whether he has a club now or has had one: a manager who never has has no league to follow. */
export function hasEverManaged(
  manager: Pick<GameStateData["manager"], "team_id" | "career_history"> | undefined,
): boolean {
  return (manager?.team_id ?? null) !== null || (manager?.career_history?.length ?? 0) > 0;
}

// The mirror carries the game's choice of competition. Read the live table by id because the
// mirror can lag behind the results and lacks the projected promotion and relegation places.
export function clubCompetitionFromGame(
  gameState: Pick<GameStateData, "league" | "manager">,
  competitions: LeagueData[],
): LeagueData | undefined {
  const teamId = gameState.manager?.team_id;
  const id = gameState.league?.id;
  if (!teamId || !id) return undefined;
  return competitions.find((c) => c.id === id && competitionIncludesClub(c, teamId));
}

// With no club the mirror follows the league of the last club he managed (the game syncs it so),
// which a sacked manager reads. A manager who has never had a club has no league: the game keeps
// the mirror on the world's first competition for him (the season's rollover reads it), and the
// screens must not show him that (#1296).
export function getUserCompetition(
  gameState: Pick<GameStateData, "competitions" | "league" | "manager">,
): LeagueData | null {
  const teamId = gameState.manager?.team_id ?? null;
  if (!hasEverManaged(gameState.manager)) {
    return null;
  }
  const competitions = gameState.competitions ?? [];

  if (teamId && competitions.length > 0) {
    const selected = clubCompetitionFromGame(gameState, competitions);
    if (selected) {
      return selected;
    }

    const domestic = competitions.find(
      (competition) =>
        competition.kind === "League" &&
        competition.scope === "Domestic" &&
        competitionIncludesClub(competition, teamId),
    );
    if (domestic) {
      return domestic;
    }

    const fallback = competitions.find((competition) =>
      competitionIncludesClub(competition, teamId),
    );
    if (fallback) {
      return fallback;
    }
  }

  return gameState.league ?? null;
}

/**
 * The competitions a screen lets the player browse: those the career follows and those the club
 * `teamId` plays in, in the world's order.
 */
export function competitionsOnShow(
  competitions: LeagueData[],
  followedIds: string[],
  teamId: string | null,
): LeagueData[] {
  if (followedIds.length === 0) {
    return competitions;
  }
  return competitions.filter(
    (competition) =>
      followedIds.includes(competition.id) ||
      (teamId !== null && competitionIncludesClub(competition, teamId)),
  );
}

export function getUserNextFixture(
  gameState: Pick<GameStateData, "competitions" | "league" | "manager">,
): FixtureData | null {
  const teamId = gameState.manager?.team_id ?? null;
  if (!teamId) {
    return null;
  }

  return findNextFixture(getClubFixtures(gameState), teamId) ?? null;
}

/**
 * Keep the usual choices first. A result elsewhere can be read without following its league, and so
 * can last season's final table (`finalTableIds`), which a renewed league shows with no result.
 */
export function includingPlayedCompetitions(
  usual: LeagueData[],
  all: LeagueData[],
  finalTableIds: string[] = [],
): LeagueData[] {
  const listed = new Set(usual.map((competition) => competition.id));
  const others = all.filter(
    (competition) =>
      !listed.has(competition.id) &&
      competition.kind !== "InternationalNation" &&
      (finalTableIds.includes(competition.id) ||
        competition.fixtures.some((fixture) => fixture.status === "Completed" && fixture.result)),
  );
  return [...usual, ...others];
}
